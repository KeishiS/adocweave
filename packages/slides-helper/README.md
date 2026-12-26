# @adocweave/slides-helper

AdocWeaveでスライドを作成するときに、LaTeX数式を静的なSVGに変換し、引用と参考文献の書式を整えます。発表先のブラウザーではNode.jsもこのパッケージも不要です。

## CLIから使う場合

通常は [スライドの作成と配布](https://github.com/KeishiS/adocweave/blob/main/docs/user-guide/slides.adoc) の手順で原稿を用意します。本文と手書きの参考文献だけなら、この補助プログラムは起動しません。

ソースから試すときは [CLIと同じリポジトリでの準備](https://github.com/KeishiS/adocweave/blob/main/docs/user-guide/release-installation.adoc#slides-helper-installation) に従います。対応するバージョンがnpmに公開済みなら、[変更履歴](https://github.com/KeishiS/adocweave/blob/main/CHANGELOG.md)で組み合わせを確認し、`X.Y.Z` を置き換えます。Node.jsの条件は [package.json](./package.json) にあります。

```console
npm install --global --ignore-scripts @adocweave/slides-helper@X.Y.Z
```

CLIは `--slides-helper`、環境変数 `ADOCWEAVE_SLIDES_HELPER`、`PATH` 上の `adocweave-slides-helper` の順で探します。原稿のディレクトリを自動探索したり、npmから自動で取得したりしません。信頼できる実行ファイルか `bin.mjs` の絶対パスを指定してください。更新と復旧は同じコマンドでバージョンを変え、削除には `npm uninstall --global @adocweave/slides-helper` を使います。

## 直接呼び出す場合

次を `request.json` に保存します。本文に1つの式を置き、発表者ノートを空にした例です。

```json
{
  "schemaVersion": 3,
  "extensions": [],
  "eqnums": "none",
  "scopes": {
    "body": {
      "equations": [{ "key": "m1", "tex": "x^2", "display": false }],
      "citations": []
    },
    "notes": { "equations": [], "citations": [] }
  }
}
```

```console
adocweave-slides-helper < request.json > result.json
```

UTF-8のJSONを1件受け取り、1件返して終了します。成功すると `status` は `ok` になり、入力と同じキーでSVGを取得できます。失敗すると `failed` と診断を返し、終了コードは1です。部分的な結果は返しません。

[入出力の型](./protocol.d.mts)を確認し、呼び出し側で次の条件を守ります。

- 本文とノートでは、採番、マクロ、引用の順序が独立しています。公開用では要求を作る前にノートを除外します。
- 各範囲で式と引用を掲載順に並べ、重複しない `key` を付けます。原稿上の位置は呼び出し側で保持し、戻り値のキーの欠落と重複を検査します。
- 脚注の数式は番号を付けないインライン式に限ります。脚注内で `\label` は定義できません。同じ範囲の脚注外にある式を参照できます。
- 追加の拡張は `color`、`cancel`、`mathtools` です。原稿による任意の拡張の取得、HTMLや外部参照の埋め込みはできません。
- 引用には書誌データとCSLのスタイル、ロケールを渡します。文書全体で引用を処理するため、後の引用によって前の表示も変わります。装飾とリンクは型にある範囲で扱い、複数の文献を1項目にまとめる書式には対応しません。

## 上限と配布

入力は4 MiB、応答は32 MiB、数式と引用は本文とノートを合わせてそれぞれ1,024件までです。個別の上限は [入力の検査](./protocol.mjs) と [引用の変換](./citations.mjs) を参照してください。

式を使うと `notices.math` にフォントとMathJaxの通知が、引用を使うと `notices.citations` に帰属表示とライセンス本文が入ります。使わない側の値は `null` です。生成物には必要な通知を同梱し、引用を使う場合は帰属も表示します。

このパッケージには [MIT License](LICENSE-MIT) または [Apache License 2.0](LICENSE-APACHE) を適用できます。同梱するライブラリとフォントの条件は [配布通知](./THIRD_PARTY_NOTICES.adoc) と `licenses/` にあります。
