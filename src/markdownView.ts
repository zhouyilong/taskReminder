import type { Root } from "mdast";
import remarkGfm from "remark-gfm";
import remarkParse from "remark-parse";
import { unified } from "unified";

const parser = unified().use(remarkParse).use(remarkGfm).freeze();

export function parseMarkdown(source: string | null | undefined): Root {
  return parser.parse(source ?? "");
}

export function isWebUrl(href: string): boolean {
  if (!/^https?:\/\/[^\s]+$/i.test(href)) return false;
  try {
    return Boolean(new URL(href).hostname);
  } catch {
    return false;
  }
}

/** 保留中文软换行前后的排版；Markdown 硬换行由独立的 break 节点标记。 */
export function markdownText(value: string): string {
  return value.replace(/([\p{Script=Han}\u3000-\u303f\uff00-\uffef])\n|\n(?=[\p{Script=Han}\u3000-\u303f\uff00-\uffef])/gu, "$1");
}
