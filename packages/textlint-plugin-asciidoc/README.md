# @adocweave/textlint-plugin-asciidoc

AsciiDocの文章をtextlintの規則で検査できます。解析に必要なWebAssemblyを同梱しているため、RustとAdocWeaveの実行ファイルは不要です。

## TODOの書き残しを検出する例

プラグインが原稿から文章を取り出し、textlintが規則に従って問題のある箇所を示します。ここでは `no-todo` を使います。

既存のプロジェクトで使う場合は、先に `npm view @adocweave/textlint-plugin-asciidoc peerDependencies` で対応するtextlintの範囲を確認してください。

```console
npm install --save-dev textlint@^15.8.0 @adocweave/textlint-plugin-asciidoc textlint-rule-no-todo
```

プロジェクトの直下に `.textlintrc.json` を作ります。

```json
{
  "plugins": ["@adocweave/asciidoc"],
  "rules": { "no-todo": true }
}
```

次の内容を `manual.adoc` として保存し、`npx textlint manual.adoc` を実行します。

```asciidoc
= 観察記録

TODO: 気温を追記する。
```

3行目が指摘されます。この行を「朝の気温は18度でした。」に書き換え、もう一度実行すると指摘が消えます。

## 検査の範囲

- 既定の拡張子は `.adoc`、`.asciidoc`、`.asc` です。追加する場合は `plugins` の値を `{ "@adocweave/asciidoc": { "extensions": [".guide"] } }` に変更します。
- 見出し、段落、リスト、引用、表、リンクの表示名、脚注、画像の代替文を検査します。コード、URL、数式、属性参照、`pass` の内容は除外します。
- `include` は展開しません。読み込み先のファイルも検査対象に指定します。`--fix` を付けても原稿は書き換わりません。

Node.jsとtextlintの条件は [package.json](https://github.com/KeishiS/adocweave/blob/main/packages/textlint-plugin-asciidoc/package.json)、バージョンごとの違いは[変更履歴](https://github.com/KeishiS/adocweave/blob/main/packages/textlint-plugin-asciidoc/CHANGELOG.md)を参照してください。

## ライセンス

[MIT License](LICENSE-MIT)または[Apache License 2.0](LICENSE-APACHE)を選べます。
