# SmoothZipper

ZIP圧縮ツール。フォルダ内の `.gitignore` を読み、 **無視ファイルを除外して** ZIPを作成する。またフォルダコピー機能もあり、バックアップ時などに無視ファイルを除外してフォルダコピーすることもできる。。Windows / macOS 対応。`node_modules`、`build`のような大量のファイルやAPIキーなどを意図せず含めてしまうのを防ぐ。

## インストール

GitHub の Releases から自分の OS 用のファイルをダウンロードして展開し、`smoothzipper`（Windows は `smoothzipper.exe`）を PATH の通った場所に置く。

- Windows: `smoothzipper-v<version>-windows-x64.zip`
- macOS: `smoothzipper-v<version>-macos-universal.tar.gz`（Apple Silicon / Intel 両対応）

macOS でダウンロードしたバイナリは署名していないため、初回は次で隔離属性を外す:
```sh
xattr -d com.apple.quarantine ./smoothzipper
```

## 使い方

```sh
smoothzipper zip  <DIR> [-o <OUTPUT>] [-f] [-x <PATTERN>]... [-i <PATTERN>]...
smoothzipper copy <SRC> [DST]         [-f] [-x <PATTERN>]... [-i <PATTERN>]...
smoothzipper list <DIR> [-a]               [-x <PATTERN>]... [-i <PATTERN>]...
smoothzipper menu            # 右クリックメニューへの登録・削除を選ぶ
smoothzipper help [COMMAND]  # ヘルプ。コマンドを指定するとその詳しい説明
```

各コマンドの詳しい説明は `smoothzipper help <COMMAND>`（例: `smoothzipper help zip`）で表示される。

| 引数・オプション | 対象 | 意味 |
|---|---|---|
| `DST` | copy | コピー先（この名前のフォルダが作られる）。省略時はフォルダ選択ダイアログで選んだフォルダの中に `<コピー元フォルダ名>` で作る（同名があれば `名前 (2)`、キャンセルで何もしない） |
| `-o, --output` | zip | 出力 zip（省略時はフォルダの隣に `<フォルダ名>.zip`） |
| `-f, --force` | zip, copy | 出力先が既にあれば上書き（copy は既存フォルダにマージ）。指定しないとエラーで止まる |
| `-x, --exclude` | zip, copy, list | 追加で除外するパターン（.gitignore 書式、複数指定可） |
| `-i, --include` | zip, copy, list | 除外されていても含めるパターン（.gitignore 書式、複数指定可） |
| `-a, --show-ignored` | list | 除外されたものも `! ` 付きで表示 |

例:
```sh
smoothzipper list MyProj -a                       # 何が入る / 除外されるか確認
smoothzipper zip MyProj -x .env -i .env.example   # .env を除外、.env.example は含める
smoothzipper copy MyProj D:\backup\MyProj
```

## 除外ルール

下ほど優先:

1. 対象フォルダ内すべての階層の `.gitignore`（深い階層が優先、同一ファイル内は後勝ち）。Git リポジトリでなくても有効
2. `--exclude`
3. `--include`
4. `.git` フォルダは常に除外

- Git と同じく、除外されたフォルダの中身は `.gitignore` の `!` では戻せない（`--include` なら戻せる）
- 対象フォルダより上の `.gitignore`、`.git/info/exclude`、グローバル設定（`core.excludesFile`）は読まない
- `.gitignore` ファイル自体は含まれる
- シンボリックリンクはスキップ（警告を表示）

## zip / copy の仕様

- zip 内は `<フォルダ名>/...` 構成、ファイル名は UTF-8（Windows 標準の展開でも文字化けしない）
- 更新日時を保持。空フォルダも保持
- zip は一時ファイルに書いてから置き換えるので、途中で失敗しても壊れた zip は残らない
- 出力先（zip ファイル / コピー先フォルダ）が対象フォルダ内にある場合、それ自体は対象から外す
- copy で、コピー先がコピー元と同じ、またはコピー元を含むフォルダの場合はエラー

## 右クリックメニュー

`smoothzipper menu` を実行すると現在の登録状況（登録済みなら登録されている実行ファイルの場所）が表示され、次から選ぶ:

```
  1) 右クリックメニューに登録する（登録済みなら登録し直す）
  2) 右クリックメニューから削除する
  q) 何もせずに終了
```

実行ファイルを移動したら登録し直す。登録されるメニュー:

- **Windows**: フォルダ右クリックに「SmoothZipper で zip」「SmoothZipper でコピー…」（HKCU に登録、管理者権限不要。Windows 11 では「その他のオプションを確認」内）
- **macOS**: `~/Library/Services` にクイックアクションを作成。Finder でフォルダを右クリック →「クイックアクション」/「サービス」

右クリックから実行した場合:

- zip: フォルダの隣に `<フォルダ名>.zip` を作る。同名があれば `名前 (2).zip` のように自動で別名
- コピー: コピー先の親フォルダをダイアログで選ぶ（`DST` 省略時と同じ）
- 結果やエラーはダイアログで表示

## ビルド

```sh
cargo build --release      # target/release/smoothzipper(.exe)
cargo test
```

macOS 版は Mac 上でビルドする。Apple Silicon / Intel 両対応の universal バイナリは、`--target aarch64-apple-darwin` と `--target x86_64-apple-darwin` でそれぞれビルドして `lipo -create` で結合する（`.github/workflows/release.yml` 参照）。

## リリース（GitHub Actions）

`.github/workflows/release.yml` が `main` への push ごとに動く（Actions 画面から手動実行も可）。

- 毎回: Windows / macOS で `cargo test`
- `Cargo.toml` の `version` に対応する Release `v<version>` がまだ無いとき: ビルドして Release を自動作成（タグ `v<version>` も作られる）
  - `smoothzipper-v<version>-windows-x64.zip`（`smoothzipper.exe` + README）
  - `smoothzipper-v<version>-macos-universal.tar.gz`（`smoothzipper` + README）

**リリース手順**: `Cargo.toml` の `version` を上げて（`cargo build` で `Cargo.lock` も更新）、commit して push するだけ。
