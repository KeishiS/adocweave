# @adocweave/wasm

ブラウザーとNode.jsでAsciiDocを解析し、HTMLや見出し、診断を取得できます。RustとAdocWeaveの実行ファイルは不要です。

```console
npm install @adocweave/wasm
```

Node.js では `@adocweave/wasm/direct`、ブラウザーでは `AdocWeaveClient` を使います。どちらも `analyze` を呼び出した時点で入力を検査し、そのときの値で原稿を解析します。`wasm/` 内の関数は検査済みのデータを受け取る内部実装です。直接呼び出さないでください。

## Node.jsでHTMLを作る

次の内容を `convert.mjs` に保存し、`node convert.mjs` を実行します。`direct` は同じプロセスで原稿を順に処理します。

```javascript
import { analyze } from "@adocweave/wasm/direct";

const { html } = await analyze({
  source: { text: "= 観察記録\n\n朝の気温は *18度* でした。" },
  products: ["html"],
});
console.log(html);
```

## CLI やエディターとの設定の共用

設定ファイルを読み込むのは利用側です。`parseConfig` には JSON の原文を渡します。`settings` は何度でも使えます。`projectOnly` にはローカル環境で使う項目の名前だけが入り、パスや属性値は含まれません。

```javascript
import { readFile } from "node:fs/promises";
import { analyze, parseConfig } from "@adocweave/wasm/direct";

const config = await readFile(".adocweave.json", "utf8");
const { settings, projectOnly } = await parseConfig(config);
const result = await analyze({
  source: { text: "操作は kbd:[Ctrl+C] です。" },
  products: ["html", "diagnostics"],
  settings,
  overrides: { html: { renderUiMacros: true } },
});
console.log(result.html, projectOnly);
```

ブラウザーでは同じクライアントの `await client.parseConfig(text)` と `await client.analyze(request)` を使います。公開する設定に秘密情報を含めないでください。

- `products` には必要な結果の名前を重複なく並べます。診断だけが必要なら `["diagnostics"]` と指定します。
- `overrides` はその呼び出しで指定した項目だけを上書きします。検査規則の `enabled` と `severity` は個別に継承し、配列は置き換えます。`roles: []` で許可するロールを解除できます。
- `policy` はアプリが指定する条件です。例えば `policy.maxDiagnostics` を `0` にすると診断の返却を止め、要求したHTMLはそのまま生成します。

[設定ファイルの例](https://github.com/KeishiS/adocweave/blob/main/docs/user-guide/project-configuration.adoc)を参照してください。

## 診断の行と列

診断の `range` はUTF-8のバイト位置です。解析に渡した文字列から一度だけ `SourceIndex` を作り、診断ごとに使い回します。原稿を編集したら作り直してください。

```javascript
import { analyze, SourceIndex } from "@adocweave/wasm/direct";

const text = "= T\n\nあ😀 <<missing>>\n";
const index = new SourceIndex(text);
const { diagnostics } = await analyze({ source: { text }, products: ["diagnostics"] });
for (const { range } of diagnostics) {
  console.log(index.positionAt(range.start));
}
```

`missing` の先頭は0始まりで行2、列6です。列は既定でJavaScriptと同じUTF-16単位です。`positionAt(15, "utf-8")` なら列10になります。文字やCRLFの途中、範囲外の位置では `RangeError` が発生します。

ブラウザーでは `@adocweave/wasm` から同じクラスを読み込めます。

`include` を展開した場合、診断の位置は展開後の文書全体が基準です。`SourceIndex` には展開後の同じ文字列が必要です。取り込み元のファイルと位置の対応付けは行いません。

## ブラウザーで原稿を解析する

編集画面では、画面操作とは別に処理を進められる Web Worker を使います。パッケージの `worker/` と `wasm/` を同じ親ディレクトリにコピーし、両方を同じオリジンから配信します。

次の例では `app.mjs` をその親ディレクトリに置き、HTMLから `<script type="module" src="./app.mjs"></script>` で読み込みます。結果はブラウザーのコンソールに出ます。

```javascript
import { AdocWeaveClient, defaultAssetUrls } from "./worker/index.mjs";

const entry = new URL("./worker/index.mjs", import.meta.url);
const client = new AdocWeaveClient(defaultAssetUrls(entry));
const controller = new AbortController();
try {
  const result = await client.analyze({
    source: { text: "= 観察記録\n\n朝の気温" },
    products: ["html", "diagnostics"],
  }, { signal: controller.signal });
  console.log(result.html, result.diagnostics);
} finally {
  client.dispose();
}
```

編集中はクライアントを使い回し、不要になった要求を `controller.abort()` で取り消します。新しい要求には新しい `AbortController` を用意し、画面を閉じるときに `dispose()` を呼びます。`direct` では取り消せません。

### Viteで配信する場合

`public/worker/` と `public/wasm/` に配置します。アプリ側では上の例のインポートと `entry` の定義を次のように変えます。`vite build --base /reader/` で構築すると、ブラウザーは `/reader/worker/` と `/reader/wasm/` から読み込みます。

```typescript
import { AdocWeaveClient, defaultAssetUrls } from "@adocweave/wasm";
const entry = new URL(`${import.meta.env.BASE_URL}worker/index.mjs`, location.origin);
```

- `.mjs` と `.js` は `text/javascript`、`.wasm` は `application/wasm` で配信します。更新時は両ディレクトリを一緒に入れ替えます。
- コンテンツセキュリティポリシー（CSP）では `script-src 'self' 'wasm-unsafe-eval'`、`worker-src 'self'`、`connect-src 'self'` を許可します。
- 信頼できない原稿の変換結果は、内容を検査して表示領域を隔離します。プレビュー用の `iframe` で `srcdoc` を使う場合は、HTML断片の先頭に `<base href="about:srcdoc">` を置くと目次のリンクがフレーム内を指します。

## 静的サイトに記事を組み込む場合

この節では [記事と目次の例](https://github.com/KeishiS/adocweave/blob/main/packages/wasm/example/article.mjs) を同梱したパッケージを使います。`example/article.mjs` がない場合は、[変更履歴](https://github.com/KeishiS/adocweave/blob/main/packages/wasm/CHANGELOG.md)で必要なバージョンを確認してください。

```console
node node_modules/@adocweave/wasm/example/article.mjs > article.html
```

サイト側で記事名を `h1` にし、目次と属性を表示する場合は、HTML、文書構造、文書ヘッダの属性をまとめて要求します。

```javascript
import { analyze } from "@adocweave/wasm/direct";

const text = "= 観察記録\n:category: 気象\n\n== 朝の気温\n\n18度でした。";
const result = await analyze({
  source: { text },
  products: ["html", "document", "headerAttributes"],
  policy: { renderDocumentTitle: false, sectionHeadingLevel: "h2" },
});
console.log(result.html, result.document.structure.headings);
console.log(new Map(result.headerAttributes).get("category"));
```

本文からは記事名、著者、改訂情報が省かれます。タイトルへの参照には同じIDを使い、タイトル内の脚注は本文に移します。

目次の表示名は `result.document.structure.headings` の `displayTitle` をIDで引きます。本文で上書きされる前の属性は `new Map(result.headerAttributes)` で参照できます。テンプレートに埋め込む文字列はHTML用にエスケープしてください。

手書きの参考文献を含む記事を印刷する場合は、`settings.html` に `bibliographyLabels: true` を指定します。本文の自動参照と一覧の両方に `[Smith 2025]` のようなラベルが付きます。自分で指定したリンクの文字列はそのまま残ります。

操作手順や和文の表示は、Worker と `direct` のどちらでも `settings.html` で調整できます。

```javascript
const settings = { html: { renderUiMacros: true, preserveCjkMacroSpace: true } };
```

- `renderUiMacros` を有効にすると、キーは `kbd`、ボタンは `span.button`、階層を含むメニューは `span.menu` になります。通常のインラインコードは `code` のままです。
- `preserveCjkMacroSpace` を有効にすると、和文とリンクや脚注などの間に入力した半角空白が残ります。改行だけなら間を空けません。

どちらも既定では無効です。チェックリストの状態は設定にかかわらず `span.checklist-marker` の `dataset.checked` から文字列 `"true"` または `"false"` として取得できます。

## 型と配布ファイル

`worker/` と `wasm/` は同じ版の型定義と一緒に更新します。見出しには `document`、属性の定義位置には `attributeOccurrences` を要求します。`syntax` は構文とバイト範囲を表示する文字列です。

導入したバージョンの型定義、[WebAssembly API](https://github.com/KeishiS/adocweave/blob/main/docs/developer-guide/core-profile.adoc#wasm-api)、[変更履歴](https://github.com/KeishiS/adocweave/blob/main/packages/wasm/CHANGELOG.md)で対応範囲を確認できます。

## ライセンス

[MIT License](https://github.com/KeishiS/adocweave/blob/main/LICENSE-MIT)または[Apache License 2.0](https://github.com/KeishiS/adocweave/blob/main/LICENSE-APACHE)を選べます。
