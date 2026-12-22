<script lang="ts">
import { computed, defineComponent, h, type VNodeChild } from "vue";
import type { Definition, PhrasingContent, Root, RootContent } from "mdast";
import { api } from "../api";
import { errorMessage } from "../format";
import { isWebUrl, markdownText, parseMarkdown } from "../markdownView";

async function openLink(event: MouseEvent, url: string) {
  event.preventDefault();
  try {
    await api.chatOpenLink(url);
  } catch (error) {
    alert(errorMessage(error));
  }
}

function renderMarkdown(root: Root): VNodeChild[] {
  const definitions = new Map<string, Definition>();
  function collectDefinitions(node: Root | RootContent) {
    if (node.type === "definition" && !definitions.has(node.identifier)) {
      definitions.set(node.identifier, node);
    } else if ("children" in node) {
      node.children.forEach(collectDefinitions);
    }
  }
  collectDefinitions(root);

  const renderLink = (url: string, children: PhrasingContent[]) => {
    const content = children.map(renderInline);
    return isWebUrl(url) ? h("a", {
      class: "markdown-link",
      href: url,
      title: url,
      onClick: (event: MouseEvent) => void openLink(event, url),
      onAuxclick: (event: MouseEvent) => event.preventDefault()
    }, content) : h("span", content);
  };

  function renderInline(node: PhrasingContent): VNodeChild {
    switch (node.type) {
      case "text": return markdownText(node.value);
      case "html": return node.value;
      case "break": return h("br");
      case "inlineCode": return h("code", { class: "markdown-code" }, node.value);
      case "strong": return h("strong", node.children.map(renderInline));
      case "emphasis": return h("em", node.children.map(renderInline));
      case "delete": return h("del", node.children.map(renderInline));
      case "link": return renderLink(node.url, node.children);
      case "linkReference": return renderLink(definitions.get(node.identifier)?.url ?? "", node.children);
      case "image":
      case "imageReference": return node.alt ?? "";
      case "footnoteReference": return h("sup", `[${node.label ?? node.identifier}]`);
    }
  }

  function renderBlock(block: RootContent): VNodeChild {
    switch (block.type) {
      case "heading":
        return h(`h${block.depth}`, { class: "markdown-heading" }, block.children.map(renderInline));
      case "paragraph": return h("p", block.children.map(renderInline));
      case "html": return h("p", block.value);
      case "code": return h("pre", { class: "markdown-codeblock" }, [h("code", block.value)]);
      case "blockquote": return h("blockquote", block.children.map(renderBlock));
      case "footnoteDefinition": return h("blockquote", [
        h("sup", `[${block.label ?? block.identifier}]`), ...block.children.map(renderBlock)
      ]);
      case "thematicBreak": return h("hr");
      case "list":
        return h(block.ordered ? "ol" : "ul", {
          start: block.ordered && block.start !== 1 ? block.start : undefined,
          class: { "is-task-list": block.children.some(item => item.checked != null) }
        }, block.children.map(item => h("li", { class: { "is-task": item.checked != null } }, [
          item.checked != null ? h("input", { type: "checkbox", checked: item.checked, disabled: true }) : null,
          ...item.children.map(renderBlock)
        ])));
      case "table": {
        const [header, ...rows] = block.children;
        const renderRow = (row: typeof header, cellTag: "td" | "th") => h("tr", header.children.map((_, column) =>
          h(cellTag, { style: { textAlign: block.align?.[column] ?? undefined } },
            row.children[column]?.children.map(renderInline) ?? [])));
        return h("div", { class: "markdown-table-wrap" }, [h("table", [
          h("thead", [renderRow(header, "th")]), h("tbody", rows.map(row => renderRow(row, "td")))
        ])]);
      }
      default: return null;
    }
  }

  return root.children.filter(node => node.type !== "definition").map(renderBlock);
}

export default defineComponent({
  name: "MarkdownView",
  props: {
    source: { type: String, default: "" },
    emptyText: { type: String, default: "" }
  },
  setup(props) {
    const nodes = computed(() => renderMarkdown(parseMarkdown(props.source)));
    return () => h("div", { class: "markdown-view" }, nodes.value.length
      ? nodes.value
      : props.emptyText ? [h("p", { class: "markdown-empty" }, props.emptyText)] : []);
  }
});
</script>

<style>
.markdown-view {
  line-height: 1.6;
  overflow-wrap: anywhere;
  user-select: text;
}

.markdown-view > :first-child,
.markdown-view li > :first-child,
.markdown-view blockquote > :first-child {
  margin-top: 0;
}

.markdown-view > :last-child,
.markdown-view li > :last-child,
.markdown-view blockquote > :last-child {
  margin-bottom: 0;
}

.markdown-view p,
.markdown-view ul,
.markdown-view ol,
.markdown-view blockquote,
.markdown-view pre,
.markdown-view .markdown-table-wrap {
  margin: 6px 0;
}

.markdown-view .markdown-heading {
  margin: 12px 0 4px;
  color: var(--text-title);
  font-weight: var(--weight-bold, 700);
  line-height: 1.4;
}

.markdown-view h1.markdown-heading { font-size: var(--font-title); }
.markdown-view h2.markdown-heading { font-size: var(--font-lead); }
.markdown-view h3.markdown-heading { font-size: var(--font-body); }
.markdown-view h4.markdown-heading,
.markdown-view h5.markdown-heading,
.markdown-view h6.markdown-heading { font-size: var(--font-body); }

.markdown-view ul,
.markdown-view ol {
  padding-left: 20px;
}

.markdown-view li + li {
  margin-top: 2px;
}

.markdown-view li > ul,
.markdown-view li > ol {
  margin: 2px 0;
}

.markdown-view li::marker {
  color: var(--text-muted);
}

.markdown-view ul.is-task-list {
  padding-left: 4px;
  list-style: none;
}

.markdown-view li.is-task {
  display: flex;
  align-items: flex-start;
  gap: 6px;
}

.markdown-view li.is-task > input {
  margin: 4px 0 0;
  accent-color: var(--primary);
  flex-shrink: 0;
}

.markdown-view li.is-task > :not(input) {
  margin: 0;
}

.markdown-view strong {
  color: var(--text-title);
  font-weight: 700;
}

.markdown-view del {
  color: var(--text-muted);
}

.markdown-view .markdown-code,
.markdown-view .markdown-codeblock {
  font-family: ui-monospace, "Cascadia Mono", Consolas, Menlo, monospace;
  font-size: var(--font-meta);
  background: var(--bg-muted);
  border: 1px solid var(--border);
  border-radius: var(--radius-mini);
}

.markdown-view .markdown-code {
  padding: 0 4px;
}

.markdown-view .markdown-codeblock {
  padding: 8px 10px;
  overflow-x: auto;
  white-space: pre;
  overflow-wrap: normal;
}

.markdown-view blockquote {
  padding: 2px 0 2px 10px;
  border-left: 3px solid var(--border-strong);
  color: var(--text-muted);
}

.markdown-view hr {
  margin: 10px 0;
  border: none;
  border-top: 1px solid var(--border);
}

.markdown-view .markdown-link {
  color: var(--primary-text);
  text-decoration: underline;
  cursor: pointer;
}

.markdown-view .markdown-table-wrap {
  overflow-x: auto;
}

.markdown-view table {
  border-collapse: collapse;
  font-size: var(--font-meta);
}

.markdown-view th,
.markdown-view td {
  padding: 4px 8px;
  border: 1px solid var(--border);
  text-align: left;
  vertical-align: top;
}

.markdown-view th {
  background: var(--bg-muted);
  color: var(--text-title);
  font-weight: 600;
}

.markdown-view .markdown-empty {
  color: var(--text-muted);
}
</style>
