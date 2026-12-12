# Rustへの移行

DeskTickをElectronからRustへ移すときの方針と、段階ごとの設計です。  
方針を変えたときは、この文書も直してください。

## なぜ移すか

- 重さ：常駐（時計だけ表示）で5プロセス、WS 336MB / Private 184MB（2026-12-13、v1.2.6で計測）。exeは約110MB
- 起動の遅さ：portable形式のexeは、起動のたびに%TEMP%へ展開する
- 更新の複雑さ：portableのスタブがアプリをジョブの中で動かすため、exeの差し替えにPowerShellをWMIでジョブの外に起動している。本物のexeでしか確かめられず、リリースの確認手順が重い（RELEASING.md）

## 方針

次の3段階で進めます。どの段階もそのままリリースでき、常駐メモリを測ってから次へ進むかを決めます。

| 段階    | 内容                                                                                | 解決すること                                | 次へ進むか決める材料                         |
| ------- | ----------------------------------------------------------------------------------- | ------------------------------------------- | -------------------------------------------- |
| 1. B    | Tauri 2。メイン側をRustで書き直し、画面（src/renderer、static）は流用               | 更新・起動時間・exeのサイズ・PowerShell依存 | 常駐メモリの実測                             |
| 2. 中間 | 時計・アラートのダイアログ・トレイをネイティブ描画。設定画面は開いたときだけWebView | 常駐メモリを純Rust並みにする                | 設定画面（HTML/TS）とRustの2言語の保守の負担 |
| 3. C    | 設定画面もネイティブUIで作り直す（第一候補はSlint）                                 | WebView2への依存とTSがなくなる              | ―                                            |

中間案で止めるのも選択肢です。CはWebView2やTSをなくしたいときだけ進めます。

Electronから移る作業（最後のElectron版の自動更新でRust版を届ける）は段階1の一度だけです。  
それ以降の段階の切り替えは、Rust版のupdaterでexeを差し替えるだけです。

## 段階をまたいで守ること

段階が進んでも捨てずに済むように、次を守ります。

1. GUIに依存しない処理は`core`クレートに置き、テストもそこに書く。段階ごとに作り直すのは`app`クレート（ウィンドウ・トレイ・画面との接続）だけにする
2. Tauri固有のAPIは`app`クレートの中に閉じ込める。`core`からTauriを参照しない
3. 画面との境界は、コマンド（画面→Rust）とイベント（Rust→画面）の一覧で決める（下の表）。BではTauriの`invoke`/`emit`、Cではネイティブ画面から同じものを呼ぶ
4. 画面とやり取りする型はRustを正とし、TSの型はRustから生成する（`specta`など）。src/shared/の型を手で二重に持たない
5. 次は全段階で互換を保つ
   - config.jsonの形式・`configVersion`・置き場所（exeと同じフォルダー）
   - 更新マニフェスト（`DeskTick-update.json`と`.sig`）の形式とEd25519の鍵。CIの署名ジョブ（scripts/sign-release.mts）はそのまま使う
   - リリースに添付するexeの名前（`DeskTick.exe`）
   - AppUserModelID（`jp.melpwill.desktick`）。変えると通知の設定が引き継がれない

## Rustの書き方

関数型の書き方・型の明瞭さ・安全性・保守性を優先します。

- 純粋な処理と副作用を分ける。`core`は値を受け取って値を返す関数を中心にし、ファイル・ネットワーク・時刻・乱数は引数（トレイトやクロージャ）で受け取る。テストで差し替えられるようにするため
- 状態は`enum`で表し、あり得ない組み合わせを型で作れないようにする（`bool`と`Option`の組み合わせで状態を表さない）
- 検証済みの値は専用の型にする（例：`Version`、`Sha256Digest`、`ExeName`、`DayOfWeek`）。検証は境界で一度だけ行い、内側では検証済みの型を受け取る
- 失敗は`Result`と`thiserror`の`enum`で返す。`unwrap`・`expect`・`panic`はテスト以外で使わない（clippyで禁止）
- ループより`Iterator`のメソッド（`map`・`filter`・`fold`など）を使う。ただし読みやすさを優先し、無理に使わない
- `unsafe`は使わない（workspaceで禁止）。Win32を呼ぶためにどうしても要る場合は、`app`の専用モジュールに閉じ込め、理由をコメントに書く
- 外から来た値（config.json・GitHubの応答・署名）は、大きさの上限を決めてから読む
- clippyは`pedantic`を有効にし、警告を残さない。整形は`cargo fmt`に任せる
- コメントとエラーメッセージは日本語で書く（今のTS版に合わせる）

### config.jsonの読み込み

TS版の`mergeSettings`と同じく、型の合わない項目は既定値（設定の変更では今の値）に戻して読み込みます。手で壊したconfig.jsonでも起動できるようにするためです。

1. JSONのまま、既定値にあるキーで、種類（JSの`typeof`）が同じ値だけを重ねる（`config::merge`）
2. Rustの型として読み、読めない項目があれば、その項目だけを既定値に戻して読み直す（`config::overlay`）
3. 配列は型に合わない要素だけを除く。カスタムアラートは足りない項目を補い、IDの重複をなくす

数値はTS版ではすべて`number`ですが、Rust版では用途に合った型（フォントの太さは`u16`、余白は`u16`など）にします。小数や範囲外の値は、2の手順で既定値に戻ります。設定画面からは整数しか入らないため、普段の使い方では違いは出ません。

## 段階1（Tauri）の設計

### 構成

Electron版のリリースを続けながら、同じリポジトリでRust版を作ります。Rust版に切り替えるときにElectronの部分を消します。

```text
Cargo.toml              … workspace
crates/
  core/                 … GUIに依存しない処理とテスト
  app/                  … Tauriの殻（tauri.conf.json、ウィンドウ、トレイ、コマンド）
src/renderer/           … 今の画面をそのまま使う
src/renderer/api.ts     … window.apiをTauriのinvoke/listenで実装する（Api型は変えない）
static/                 … 今のHTMLをそのまま使う
```

画面はwindow.api（Api型、src/preload.ts）だけを通してメイン側と話しているので、Api型を変えずにTauri版の実装に差し替えれば、画面のコードはほぼ変えずに済みます。

### メイン側の対応表

| 今のファイル（src/main/）                                        | Rust（core）                        | 備考                                                                   |
| ---------------------------------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------- |
| store.ts、shared/configVersion.ts、shared/merge.ts               | `store`                             | 部分更新（DeepPartial）はserde_json::Valueで深くマージしてから読み込む |
| shared/settings.ts、shared/alerts.ts、shared/types.ts            | `model`                             | TSの型はここから生成する                                               |
| alertScheduler.ts、alertPause.ts                                 | `alerts`                            |                                                                        |
| ntp.ts                                                           | `ntp`                               | UDPで直接                                                              |
| updater.ts、updateManifest.ts、updateKeys.ts、`githubRelease.ts` | `update`                            | 検証は`ed25519-dalek`（SPKIのDERを`pkcs8`の機能でそのまま読む）        |
| updateFiles.ts                                                   | `update`（差し替え部分は`app`）     | 実行中のexeを`.old`にリネームして置き換える。PowerShellは使わない      |
| http.ts                                                          | `http`                              | 最大バイト数・タイムアウトの制限を引き継ぐ                             |
| releaseNotes.ts                                                  | `release_notes`                     |                                                                        |
| fonts.ts                                                         | `app`（DirectWrite）                | PowerShellをやめる                                                     |
| notifier.ts、toastXml.ts                                         | `app`（`windows`クレートでWinRT）   | 公式の通知プラグインは独自のトーストXMLに対応していない                |
| alertDialogs.ts、displays.ts、placement.ts                       | 計算は`core`、ウィンドウ操作は`app` |                                                                        |
| cli.ts、paths.ts、appInfo.ts                                     | `core`                              | `PORTABLE_EXECUTABLE_*`は不要になる                                    |
| main.ts                                                          | `app`                               | トレイ・メニュー・単一起動・自動起動・メッセージボックス               |

### コマンドとイベント

今のApi型（src/preload.ts）をそのまま一覧にしたものです。名前はRust側の関数名です。

| Api                                            | 種類     | Rust                                                     | 備考                                                                                      |
| ---------------------------------------------- | -------- | -------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| getSettings / updateSettings / resetSettings   | コマンド | `settings_get` / `settings_update` / `settings_reset`    |                                                                                           |
| onSettings                                     | イベント | `settings:changed`                                       |                                                                                           |
| onShowTab                                      | イベント | `settings:tab`                                           | 設定ウィンドウだけに送る                                                                  |
| reportSize / moveToDefault                     | コマンド | `clock_size` / `clock_reset_position`                    |                                                                                           |
| reportAlertDialogSize                          | コマンド | `alert_dialog_size`                                      | 呼んだウィンドウを引数で受け取る                                                          |
| getNtpStatus / syncNtp                         | コマンド | `ntp_status` / `ntp_sync`                                |                                                                                           |
| onNtpStatus                                    | イベント | `ntp:status`                                             |                                                                                           |
| testAlert                                      | コマンド | `alert_test`                                             |                                                                                           |
| listFonts / listDisplays                       | コマンド | `fonts_list` / `displays_list`                           |                                                                                           |
| getAutoStart / setAutoStart                    | コマンド | `autostart_get` / `autostart_set`                        | HKCUのRunキー                                                                             |
| getAppInfo                                     | コマンド | `app_info`                                               |                                                                                           |
| openSettingsFolder / openLicenses              | コマンド | `open_settings_folder` / `open_licenses`                 | ライセンスはLICENSES.chromium.htmlに代えて、Rustのクレートの一覧を`cargo-about`などで作る |
| getUpdateStatus / checkUpdate / installUpdate  | コマンド | `update_status` / `update_check` / `update_install`      |                                                                                           |
| restartToUpdate / openReleasePage / skipUpdate | コマンド | `update_restart` / `update_open_release` / `update_skip` |                                                                                           |
| onUpdateStatus                                 | イベント | `update:status`                                          |                                                                                           |
| getReleaseNotes                                | コマンド | `release_notes_get`                                      |                                                                                           |

Electronのメインが直接やっていたことのうち、次は画面側へ移します。

- 時計ウィンドウのEscapeで終了：画面のkeydownから`app_quit`を呼ぶ
- 時計の右クリックメニュー（`system-context-menu`）：画面のcontextmenuから`clock_menu`を呼び、Rustがネイティブのメニューを出す

### 実機で確かめること

段階1を作り始めたら、最初の試作で次を確かめます。だめなら方針を見直します。

- [ ] 透明・枠なし・影なしの時計ウィンドウが、今と同じ見た目になる
- [ ] 最前面：Electronの`"screen-saver"`レベルと同じく、全画面のアプリやタスクバーより上に出るか
- [ ] トースト：同じAppUserModelIDで、無音・OKボタン付きの通知が出るか
- [ ] スリープからの復帰（`WM_POWERBROADCAST`）でNTPを同期し直せるか
- [ ] exeの自己差し替え：実行中のexeを`.old`にして新しいexeで起動し直し、`.old`を消せるか
- [ ] 常駐メモリ（時計だけ表示）：上の336MB / 184MBと比べる

### Electron版からの移行

1. Rust版の最初のバージョンを、今と同じ手順・同じ鍵で署名してリリースする（ファイル名は`DeskTick.exe`）
2. Electron版のupdaterがそれをダウンロードし、終了後にPowerShellで差し替えて、Rust版が起動する
3. Rust版は起動時に、Electron版が残した`DeskTick.exe.old`（約110MB）・`.new`・`.new.json`を片付ける
4. config.jsonは同じフォルダーのものをそのまま読む

この更新だけは、RELEASING.mdの「更新の処理を変えたとき」と同じ手順で、Electron版からRust版へ実際に更新できることを確かめてから出します。

## PRの分け方

段階1は長く続くブランチにせず、小さなPRに分けて順にmainへ入れます。  
Rust版のコードはCIでもビルドでも使われないため、mainに入れてもElectron版のリリースには影響しません。

| 順  | ブランチ                | 中身                                                      |
| --- | ----------------------- | --------------------------------------------------------- |
| 1   | `add/rust-core`         | この文書と、coreの前半（version・config・alerts・update） |
| 2   | `add/rust-core-runtime` | coreの残り（updaterの状態・NTP・スケジューラーなど）      |
| 3   | `add/tauri-app`         | Tauriの殻と画面の接続                                     |
| 4   | `update/ci-rust`        | CIをRust版のビルドに切り替える                            |
| 5   | `release/v2.0.0`        | Electron版からの移行のリリース                            |

「実機で確かめること」の試作は、3の前に挟んでもかまいません。

## リリースの単位

Rust版のリリースは段階ごとに1回です。PRごとには出しません（2026-12-13に決定）。

- 1〜3のPRでは出さない。Rust版のコードはビルドされず、利用者に届く変化がないため
- その間も、Electron版の修正（1.2.x）は今までどおりmainから出せる
- 4（CIの切り替え）を入れると、mainから出るのがRust版になる。4と5は続けて入れ、間にElectron版のリリースを挟まない
- Rust版の最初の版はv2.0.0にする。中身が丸ごと変わり、WebView2が必要になるなど前提も変わるため。問題が出たときに「2.0.0以降か1.xか」で切り分けられる
- 段階2・3は作り替えなので、2.1.0・2.2.0のようにマイナー版を上げる
- 4で、バージョンの正をCargo.toml（とtauri.conf.json）に一本化し、CIがタグと照合する先もそちらに変える

### 移行のリリースの確かめ方

RELEASING.mdの「更新の処理を変えたとき」と同じく、中身が同じでバージョンだけ違うものを2つ作って確かめます。

1. Rust版のv2.0.0とv2.0.1を、中身を同じにしてプレリリースで作る
2. v2.0.1を正式なリリースにする
3. 次の2つを確かめる
   - v1.2.6 → v2.0.1：Electron版からRust版へ移れるか。config.jsonを引き継げるか、`DeskTick.exe.old`（約110MB）が片付くか
   - v2.0.0 → v2.0.1：Rust版どうしで、自己差し替えによって更新できるか
4. うまくいけば、v2.0.0のリリースを消す（欠番になる）。失敗したら、すぐにv2.0.1をプレリリースに戻す

Electron側に、移行のための橋渡しのリリースは要らない見込みです。v1.2.6のupdaterは署名を確かめたexeに差し替えるだけで、中身がElectronかどうかを問わないためです。

## 進み具合

- [x] 方針を決める（2026-12-13）
- [x] PR 1 `add/rust-core`をマージ（#33）。fmt・lint・カバレッジ100%の設定（`cargo lint`・`cargo cov`）とCONTRIBUTING.md・RELEASING.mdの追記も含む
- [ ] 段階1：試作で「実機で確かめること」を確認する
- [x] 段階1：coreクレートを作る（PR 2 `add/rust-core-runtime`で残りを移植。マージ待ち）
  - [x] workspaceとlintの設定（Cargo.toml、clippy.toml）
  - [x] `version`：バージョンの読み取りと比較
  - [x] `config`：設定の型・既定値・config.jsonの読み書き・版の変換（実際のconfig.jsonと壊したconfig.jsonで、TS版と結果が一致することを確認）
  - [x] `alerts`：アラートの型・既定値・知らせる時刻の判定・文面
  - [x] `update`：マニフェストの読み取りと署名の検証（v1.2.6の本物の署名で確認）
  - [x] `update`：更新の状態の管理・GitHubのリリース情報・exeの書き込みと差し替え（本物のGitHubでv1.2.6を見つけられることを確認）
  - [x] `net`：HTTPS GET（reqwestのblocking、native-tls、OSのプロキシ設定）
  - [x] `ntp`（ntp.nict.jpで確認）
  - [x] `alerts`：スケジューラーと一時停止
  - [x] `placement`：ディスプレイの選択と時計・ダイアログの配置
  - [x] `config::ConfigStore`：config.jsonの保存と、手で編集されたときの読み直し
  - [x] `release_notes`
  - 設計：`core`は同期（ブロッキング）で書き、タイマー・スレッド・ファイルの監視・遅延保存の間隔は`app`が持つ。時刻は引数で受け取る
  - `app`に残したもの：トースト（WinRT）・フォント一覧（DirectWrite）・自動起動・アプリ情報・ウィンドウ操作・exeの起動し直し
- [ ] 段階1：Tauriの殻と画面をつなぐ
- [ ] 段階1：CIをRust版のビルドに切り替える
- [ ] 段階1：Electron版からの移行をリリースする
- [ ] 段階1の常駐メモリを測り、段階2へ進むかを決める
