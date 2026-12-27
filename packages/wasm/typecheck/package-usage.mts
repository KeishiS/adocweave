import { parseConfig } from "@adocweave/wasm/direct";
import {
  AdocWeaveClient,
  type AnalyzeResult,
  type ParsedConfig,
  defaultAssetUrls,
} from "@adocweave/wasm";

const client = new AdocWeaveClient(
  defaultAssetUrls(new URL("./node_modules/@adocweave/wasm/worker/index.mjs", import.meta.url)),
);
const config: ParsedConfig = await parseConfig('{"schemaVersion":3}');
const result: Promise<AnalyzeResult> = client.analyze({
  source: { text: "= Package import" },
  products: ["html"],
  settings: config.settings,
});
console.log((await result).html);
client.dispose();
