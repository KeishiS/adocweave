// この例では、サイトのテンプレートで記事タイトルと目次を表示します。
export const articleRequest = {
  source: {
    text: `= 読書記録
Some Author
v1.0, 2026-01-01
:category: diary
:book: 本

[#first]
== {book}の *感想*

:category: review

次は <<second,二つ目>>。 footnote:[参考資料]

[#second]
== {book}の *感想*

戻る <<first,一つ目>>。
`,
  },
  products: {
    html: { renderDocumentTitle: false, sectionHeadingLevel: "h2" },
    headerAttributes: true,
    document: true,
  },
};

function escape(value) {
  return value.replaceAll("&", "&amp;").replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;").replaceAll('"', "&quot;");
}

export function renderArticle({ html, document, headerAttributes }) {
  const { headings, toc } = document.structure;
  const title = headings.find((heading) => heading.kind === "document-title");
  const labels = new Map(headings.map(({ id, displayTitle }) => [id, displayTitle]));
  const category = new Map(headerAttributes).get("category") ?? "";
  const links = toc.map(({ id }) =>
    `<li><a href="#${encodeURIComponent(id)}">${escape(labels.get(id))}</a></li>`
  ).join("\n");

  return `<!doctype html>
<html lang="ja">
<head><meta charset="utf-8"><title>${escape(title.displayTitle)}</title></head>
<body>
<article>
<h1 id="${escape(title.id)}">${escape(title.displayTitle)}</h1>
<p>${escape(category)}</p>
<nav aria-label="目次"><ol>${links}</ol></nav>
${html}</article>
</body>
</html>`;
}

if (import.meta.main) {
  const { analyze } = await import("@adocweave/wasm/direct");
  console.log(renderArticle(await analyze(articleRequest)));
}
