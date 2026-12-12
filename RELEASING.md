# DeskTickのリリース

## 手順

1. package.jsonのバージョンを上げてコミットする
2. 同じバージョンのタグ（例：v1.1.0）を作ってpushする
3. CIが作ったプレリリースのexeをダウンロードし、起動して動作を確かめる
4. 正式なリリースにする（`gh release edit v1.1.0 --prerelease=false --latest`）

ghを使わない場合は、リリースの編集画面で「Set as a pre-release」を外し、「Set as the latest release」を選んでも同じです。

タグをpushすると、CI（`.github/workflows/ci.yml`）が次の順に実行します。

| ジョブ        | 内容                                                                                    |
| ------------- | --------------------------------------------------------------------------------------- |
| check / test  | lint・整形・型チェック・テスト                                                          |
| build-windows | タグとpackage.jsonのバージョンが一致するか確かめ、exeをビルドする                       |
| sign          | 更新用のマニフェスト（DeskTick-update.json）を作って署名する                            |
| release       | GitHubのリリースを作り、DeskTick.exe・config.json・DeskTick-update.json・.sigを添付する |

アプリの更新機能は、DeskTick-update.jsonの署名を確かめてからDeskTick.exeをダウンロードします。  
署名がないリリースは、アプリからは更新できません。

CIはプレリリースとして作ります。  
アプリは最新の正式なリリース（GitHub APIの`releases/latest`）だけを見るので、正式にするまでは利用者に更新が届きません。

## 更新の処理を変えたとき

更新の処理（src/main/updater.ts、src/main/updateFiles.tsなど）を変えたときは、変えたバージョンから次のバージョンへ実際に更新できるかを確かめてから出します。  
手元のテストだけでは足りません。exeはportable形式のスタブから起動され、アプリはジョブの中で動くため、終了後も動き続ける処理（exeの差し替え）は本物のexeでしか確かめられません（v1.1.0〜v1.2.0の自動更新が失敗した原因）。

プレリリースはアプリから見えないため、中身が同じでバージョンだけ違うものを2つ作って確かめ、新しい方をそのまま正式なリリースにします（例：v1.2.3で確かめてv1.2.4を出す）。  
immutable releasesを有効にしているため、一度公開したリリースのタグ名は、削除しても使い直せません。確認に使った番号は欠番になります。

1. v1.2.3とv1.2.4を、上の手順1・2でプレリリースとして作る
2. 普段使いのDeskTickを終了し、別のフォルダーにv1.2.3のDeskTick.exeとconfig.jsonを置いて起動する
3. v1.2.4を正式なリリースにする（この時点から、利用者にもv1.2.4が届く）
4. 「再起動して更新」で、新しいバージョンが起動し、DeskTick.exe.oldが1分後に消えることを確かめる
5. exeをv1.2.3に戻し、「更新する」→「あとで」→ トレイの「終了」で、終了後にexeが差し替わり、自動では起動しないことを確かめる
6. exeをv1.2.3に戻し、「更新する」→「あとで」の後、DeskTickを終了せずにWindowsを再起動する。再起動後にv1.2.3を起動すると、すぐに新しいバージョンで起動し直し、DeskTick.exe.newとDeskTick.exe.new.jsonが残らないことを確かめる
7. うまくいけば、リリースノートを書き、v1.2.3のリリースを削除する（`gh release delete v1.2.3`。タグは使い直せないので残す）

失敗したら、すぐにv1.2.4をプレリリースに戻します（`gh release edit v1.2.4 --prerelease`）。  
`gh release view --json tagName`で、それより前のバージョンが最新に戻ったことを確かめてください（戻っていなければ`gh release edit <前のタグ> --latest`）。

差し替えが起きないときは、イベントビューアーの「Windows PowerShell」ログで、差し替え用のPowerShellが起動（ID 400）・終了（ID 403）したかを確かめられます。  
起動役と差し替え用の2つが記録されていれば、ヘルパーは動いています。記録がなければ、アプリと一緒に終了させられています。

## 署名の鍵

署名の秘密鍵は、GitHubのEnvironment「release」のシークレットUPDATE_SIGNING_KEYに置きます。  
秘密鍵を扱うジョブ（sign）では、依存パッケージを入れずにNode.jsの標準機能だけで署名します（scripts/sign-release.mts）。
アプリに埋め込んだ公開鍵（src/main/updateKeys.ts）で検証できない場合、リリースは作られません。

Environment「release」には、デプロイできるタグをv*に限定する、承認者を付けるなどの保護を設定する。

## 鍵を作り直すとき

古い鍵で署名を確かめるバージョンを使っている人も更新できるように、公開鍵は1つずつ入れ替えます。

1. node scripts/keygen.mts <リポジトリの外のパス> で鍵ペアを作る
2. 新しい公開鍵をUPDATE_PUBLIC_KEYSに追加したバージョンを、古い秘密鍵で署名してリリースする
3. シークレットを新しい秘密鍵に替え、次のリリースで古い公開鍵を外す

Rust版への移行中は、公開鍵がsrc/main/updateKeys.tsとcrates/core/src/update/mod.rsの両方にあります。2と3では両方を同じように変えてください。
