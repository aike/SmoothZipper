//! エクスプローラー / Finder の右クリックメニューへの登録・解除。

use anyhow::Result;

/// メニュー項目: (識別子, 表示名, サブコマンド)
const ITEMS: &[(&str, &str, &str)] = &[
    ("SmoothZipper.Zip", "SmoothZipper で zip", "zip"),
    ("SmoothZipper.Copy", "SmoothZipper でコピー…", "copy"),
];

/// 旧バージョンで登録していた項目: (識別子, 表示名)。登録・削除時に掃除する。
#[allow(dead_code)]
const LEGACY: &[(&str, &str)] = &[
    ("SmoothZip.Zip", "SmoothZip で zip"),
    ("SmoothZip.Copy", "SmoothZip でコピー…"),
];

/// 右クリックメニューの登録に対応している OS か
pub const SUPPORTED: bool = cfg!(any(windows, target_os = "macos"));

/// 登録状況
pub enum Status {
    NotInstalled,
    /// `exe` は登録されている実行ファイルのパス（分かる場合）
    Installed { exe: Option<String> },
}

#[cfg(windows)]
pub fn status() -> Status {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let path = format!(r"Software\Classes\Directory\shell\{}\command", ITEMS[0].0);
    match RegKey::predef(HKEY_CURRENT_USER).open_subkey(&path) {
        Ok(key) => {
            let cmd: String = key.get_value("").unwrap_or_default();
            // `"C:\path\smoothzipper.exe" --gui zip "%1"` から実行ファイルのパスを取り出す
            let exe = cmd
                .strip_prefix('"')
                .and_then(|s| s.split('"').next())
                .map(str::to_string);
            Status::Installed { exe }
        }
        Err(_) => Status::NotInstalled,
    }
}

#[cfg(target_os = "macos")]
pub fn status() -> Status {
    match services_dir() {
        Ok(dir) if dir.join(format!("{}.workflow", ITEMS[0].1)).exists() => {
            Status::Installed { exe: None }
        }
        _ => Status::NotInstalled,
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn status() -> Status {
    Status::NotInstalled
}

#[allow(dead_code)]
fn all_ids() -> impl Iterator<Item = &'static str> {
    ITEMS.iter().map(|i| i.0).chain(LEGACY.iter().map(|l| l.0))
}

#[allow(dead_code)]
fn all_labels() -> impl Iterator<Item = &'static str> {
    ITEMS.iter().map(|i| i.1).chain(LEGACY.iter().map(|l| l.1))
}

#[cfg(windows)]
fn remove_win_keys<'a>(ids: impl Iterator<Item = &'a str>) -> Result<()> {
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for id in ids {
        let path = format!(r"Software\Classes\Directory\shell\{id}");
        match hkcu.delete_subkey_all(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

#[cfg(windows)]
pub fn install() -> Result<String> {
    use anyhow::Context;
    use winreg::RegKey;
    use winreg::enums::HKEY_CURRENT_USER;

    let exe = std::env::current_exe().context("実行ファイルの場所を取得できません")?;
    let exe = exe.display().to_string();
    remove_win_keys(LEGACY.iter().map(|l| l.0))?;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    for (id, label, sub) in ITEMS {
        let path = format!(r"Software\Classes\Directory\shell\{id}");
        let (key, _) = hkcu.create_subkey(&path)?;
        key.set_value("", &label.to_string())?;
        key.set_value("Icon", &exe)?;
        let (cmd, _) = key.create_subkey("command")?;
        cmd.set_value("", &format!("\"{exe}\" --gui {sub} \"%1\""))?;
    }
    Ok(format!(
        "フォルダの右クリックメニューに登録しました（実行ファイル: {exe}）。\n\
         Windows 11 では「その他のオプションを確認」の中に表示されます。\n\
         実行ファイルを移動した場合は、再度 smoothzipper menu で登録し直してください。"
    ))
}

#[cfg(windows)]
pub fn uninstall() -> Result<String> {
    remove_win_keys(all_ids())?;
    Ok("右クリックメニューから削除しました。".into())
}

#[cfg(target_os = "macos")]
pub fn install() -> Result<String> {
    use anyhow::Context;
    use std::fs;

    let exe = std::env::current_exe().context("実行ファイルの場所を取得できません")?;
    let exe = exe.display().to_string();
    let services = services_dir()?;
    remove_mac_workflows(&services, LEGACY.iter().map(|l| l.1))?;
    for (i, (_, label, sub)) in ITEMS.iter().enumerate() {
        let contents = services.join(format!("{label}.workflow")).join("Contents");
        fs::create_dir_all(&contents)?;
        fs::write(contents.join("Info.plist"), mac::info_plist(label))?;
        let script = format!(
            "for f in \"$@\"; do\n  {} --gui {sub} \"$f\"\ndone\n",
            mac::sh_quote(&exe)
        );
        fs::write(contents.join("document.wflow"), mac::document_wflow(&script, i))?;
    }
    let _ = std::process::Command::new("/System/Library/CoreServices/pbs")
        .arg("-flush")
        .status();
    Ok(format!(
        "Finder のクイックアクションに登録しました（{}）。\n\
         フォルダを右クリック →「クイックアクション」またはサービスから実行できます。\n\
         表示されない場合は システム設定 → キーボード → キーボードショートカット → サービス で有効にしてください。",
        services.display()
    ))
}

#[cfg(target_os = "macos")]
pub fn uninstall() -> Result<String> {
    let services = services_dir()?;
    remove_mac_workflows(&services, all_labels())?;
    let _ = std::process::Command::new("/System/Library/CoreServices/pbs")
        .arg("-flush")
        .status();
    Ok("クイックアクションを削除しました。".into())
}

#[cfg(target_os = "macos")]
fn remove_mac_workflows<'a>(
    services: &std::path::Path,
    labels: impl Iterator<Item = &'a str>,
) -> Result<()> {
    for label in labels {
        let dir = services.join(format!("{label}.workflow"));
        if dir.exists() {
            std::fs::remove_dir_all(&dir)?;
        }
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn services_dir() -> Result<std::path::PathBuf> {
    let home = std::env::var_os("HOME").ok_or_else(|| anyhow::anyhow!("HOME が設定されていません"))?;
    Ok(std::path::PathBuf::from(home).join("Library/Services"))
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn install() -> Result<String> {
    anyhow::bail!("この OS では右クリックメニューの登録に対応していません")
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn uninstall() -> Result<String> {
    anyhow::bail!("この OS では右クリックメニューの登録に対応していません")
}

#[cfg(any(target_os = "macos", test))]
#[allow(dead_code)]
mod mac {
    pub fn sh_quote(s: &str) -> String {
        format!("'{}'", s.replace('\'', r"'\''"))
    }

    pub fn xml_escape(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    pub fn info_plist(label: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>NSServices</key>
	<array>
		<dict>
			<key>NSMenuItem</key>
			<dict>
				<key>default</key>
				<string>{label}</string>
			</dict>
			<key>NSMessage</key>
			<string>runWorkflowAsService</string>
			<key>NSRequiredContext</key>
			<dict>
				<key>NSApplicationIdentifier</key>
				<string>com.apple.finder</string>
			</dict>
			<key>NSSendFileTypes</key>
			<array>
				<string>public.folder</string>
			</array>
		</dict>
	</array>
</dict>
</plist>
"#,
            label = xml_escape(label)
        )
    }

    pub fn document_wflow(script: &str, index: usize) -> String {
        // UUID は固定値で十分（ワークフロー内で一意であればよい）
        let uuid = |n: usize| format!("5A3C0E7E-0000-4000-8000-{:012X}", index * 16 + n);
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>AMApplicationBuild</key>
	<string>523</string>
	<key>AMApplicationVersion</key>
	<string>2.10</string>
	<key>AMDocumentVersion</key>
	<string>2</string>
	<key>actions</key>
	<array>
		<dict>
			<key>action</key>
			<dict>
				<key>AMAccepts</key>
				<dict>
					<key>Container</key>
					<string>List</string>
					<key>Optional</key>
					<true/>
					<key>Types</key>
					<array>
						<string>com.apple.cocoa.string</string>
					</array>
				</dict>
				<key>AMActionVersion</key>
				<string>2.0.3</string>
				<key>AMApplication</key>
				<array>
					<string>Automator</string>
				</array>
				<key>AMParameterProperties</key>
				<dict>
					<key>COMMAND_STRING</key>
					<dict/>
					<key>CheckedForUserDefaultShell</key>
					<dict/>
					<key>inputMethod</key>
					<dict/>
					<key>shell</key>
					<dict/>
					<key>source</key>
					<dict/>
				</dict>
				<key>AMProvides</key>
				<dict>
					<key>Container</key>
					<string>List</string>
					<key>Types</key>
					<array>
						<string>com.apple.cocoa.string</string>
					</array>
				</dict>
				<key>ActionBundlePath</key>
				<string>/System/Library/Automator/Run Shell Script.action</string>
				<key>ActionName</key>
				<string>Run Shell Script</string>
				<key>ActionParameters</key>
				<dict>
					<key>COMMAND_STRING</key>
					<string>{script}</string>
					<key>CheckedForUserDefaultShell</key>
					<true/>
					<key>inputMethod</key>
					<integer>1</integer>
					<key>shell</key>
					<string>/bin/bash</string>
					<key>source</key>
					<string></string>
				</dict>
				<key>BundleIdentifier</key>
				<string>com.apple.RunShellScript</string>
				<key>CFBundleVersion</key>
				<string>2.0.3</string>
				<key>CanShowSelectedItemsWhenRun</key>
				<false/>
				<key>CanShowWhenRun</key>
				<true/>
				<key>Category</key>
				<array>
					<string>AMCategoryUtilities</string>
				</array>
				<key>Class Name</key>
				<string>RunShellScriptAction</string>
				<key>InputUUID</key>
				<string>{in_uuid}</string>
				<key>OutputUUID</key>
				<string>{out_uuid}</string>
				<key>UUID</key>
				<string>{uuid}</string>
				<key>UnlocalizedApplications</key>
				<array>
					<string>Automator</string>
				</array>
				<key>isViewVisible</key>
				<integer>1</integer>
			</dict>
			<key>isViewVisible</key>
			<integer>1</integer>
		</dict>
	</array>
	<key>connectors</key>
	<dict/>
	<key>workflowMetaData</key>
	<dict>
		<key>applicationBundleID</key>
		<string>com.apple.finder</string>
		<key>serviceApplicationBundleID</key>
		<string>com.apple.finder</string>
		<key>serviceInputTypeIdentifier</key>
		<string>com.apple.Automator.fileSystemObject.folder</string>
		<key>serviceOutputTypeIdentifier</key>
		<string>com.apple.Automator.nothing</string>
		<key>serviceProcessesInput</key>
		<integer>0</integer>
		<key>workflowTypeIdentifier</key>
		<string>com.apple.Automator.servicesMenu</string>
	</dict>
</dict>
</plist>
"#,
            script = xml_escape(script),
            in_uuid = uuid(1),
            out_uuid = uuid(2),
            uuid = uuid(3),
        )
    }
}
