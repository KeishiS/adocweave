/** 解析に渡した原稿ごとに一度作り、複数の診断で共有します。 */
export declare class SourceIndex {
  constructor(text: string);
  /** UTF-8のバイト位置を0始まりの行と列に変換します。文字やCRLFの途中、範囲外ではRangeErrorを投げます。 */
  positionAt(offset: number, encoding?: "utf-8" | "utf-16"): { line: number; character: number };
}
