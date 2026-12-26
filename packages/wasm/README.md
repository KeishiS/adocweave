# AdocWeave WebAssembly package

[![npm](https://img.shields.io/npm/v/%40adocweave%2Fwasm?label=npm)](https://www.npmjs.com/package/@adocweave/wasm)
[![License](https://img.shields.io/npm/l/%40adocweave%2Fwasm)](#ライセンス)

`@adocweave/wasm`は、AsciiDoc文書の解析とHTML変換をブラウザとNode.jsで利用するためのWebAssemblyライブラリです。

## インストール

```console
npm install @adocweave/wasm
```

## 入口の選択

| 入口 | 用途 | 処理の取り消し |
|---|---|---|
| `@adocweave/wasm` | ブラウザのWeb Worker | `AbortSignal`に対応 |
| `@adocweave/wasm/direct` | Node.jsでの逐次処理 | 非対応 |

ブラウザでは既定の入口を使います。Web Workerで処理するため、文書の編集中も画面操作を続けられます。
静的サイトの生成など、Node.jsで処理を一つずつ実行する場合は`direct`を使います。

## ブラウザ

```javascript
import { AdocWeaveClient, defaultAssetUrls } from "@adocweave/wasm";

const entryUrl = new URL("./worker/index.mjs", import.meta.url);
const client = new AdocWeaveClient(defaultAssetUrls(entryUrl));
const controller = new AbortController();

const result = await client.analyze({
  source: { text: "= Title\n\nAsciiDoc text" },
  products: { html: true },
}, { signal: controller.signal });

preview.textContent = result.html;
```

入力が変わり、前の処理が不要になった場合は`controller.abort()`を呼びます。異なる文書を同時に処理する場合は、文書ごとにclientを作成します。

## Node.js

```javascript
import { analyze } from "@adocweave/wasm/direct";

const result = await analyze({
  source: { id: "docs/example.adoc", text: source },
  products: { html: true },
});
```

同梱したWebAssemblyは最初の呼び出しで初期化されます。通常はWebAssemblyファイルの場所を指定する必要はありません。

## `canonicalAst`を使っていた場合の移行

Workerと`direct`のどちらでも、`products`から`canonicalAst`を削除します。`false`を指定していた場合も項目ごと削除してください。残っていると、ほかに有効な指定があっても要求全体が`invalid-request`で失敗します。

たとえば見出しを取得するには、`document`を要求して結果を直接参照します。

```javascript
const { document } = await analyze({
  source: { text: "= 記録\n\n== 本の感想" },
  products: { document: true },
});
console.log(document.structure.headings);
```

属性の出現箇所には`attributeOccurrences`を、構文要素とトークンのバイト範囲を確認するには`syntax`を指定します。`syntax`は人が読める文字列です。JSONとして解析することはできません。

表のセルやインライン要素を含む文書全体を親子関係に沿ってたどる用途には、WebAssemblyの出力だけで置き換えられる項目がありません。必要な場合は、Rustの`adocweave-core`で`Analysis::document()`からブロックをたどる方法を検討してください。

## 静的サイトへの記事の組み込み

サイトのテンプレートで記事名を`h1`にする場合は、本文のタイトルを省き、最初の節を`h2`にします。同梱の[記事と目次の例](https://github.com/KeishiS/adocweave/blob/main/packages/wasm/example/article.mjs)をNode.js 24の開発環境で実行すると、1つの原稿から記事のHTMLを生成できます。

```console
node node_modules/@adocweave/wasm/example/article.mjs > article.html
```

例では、次の設定で本文と目次の情報を一緒に取得します。

```javascript
import { analyze } from "@adocweave/wasm/direct";

const { html, document, headerAttributes } = await analyze({
  source: { text: source },
  products: {
    html: { renderDocumentTitle: false, sectionHeadingLevel: "h2" },
    document: true,
    headerAttributes: true,
  },
});
const category = new Map(headerAttributes).get("category");
const labels = new Map(document.structure.headings.map(h => [h.id, h.displayTitle]));
```

`category`には本文中で変更する前の値が入ります。目次の各項目は`labels.get(entry.id)`で表示名を取得します。同じ名前の節が複数あっても、リンク先はIDで区別できます。サイト側で表示する文字列と属性値はHTML用にエスケープしてください。

タイトルを省くと著者と改訂情報も本文には表示されません。この例ではどちらも省略しています。必要ならテンプレートで別途表示します。タイトルを参照するリンクのために、テンプレートの`h1`には元のタイトルと同じIDを付けます。タイトル内の脚注は参照元が消えるため本文へ移してください。

## ブラウザへの配備

`worker`と`wasm`の相対位置を保ったまま、同じオリジンから配信してください。`defaultAssetUrls`には、配備した`worker/index.mjs`のURLを渡します。

`.mjs`と`.js`は`text/javascript`、`.wasm`は`application/wasm`として配信します。CSPでは、少なくとも`script-src 'self' 'wasm-unsafe-eval'`、`worker-src 'self'`および`connect-src 'self'`を許可してください。

詳しい配備方法は[WebAssemblyライブラリの配備](https://github.com/KeishiS/adocweave/blob/main/docs/user-guide/release-installation.adoc#wasm-library-deployment)、APIは[WebAssembly API](https://github.com/KeishiS/adocweave/blob/main/docs/developer-guide/core-profile.adoc#wasm-api)を参照してください。

## ライセンス

[MIT License](LICENSE-MIT)または[Apache License 2.0](LICENSE-APACHE)を選択できます。
