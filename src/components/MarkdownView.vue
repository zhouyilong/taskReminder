<script lang="ts">
// 只以文本节点渲染（不使用 v-html）。链接交给后端用系统浏览器打开，避免应用窗口跳走。
import { computed, defineComponent, h, type VNodeChild } from "vue";
import { api } from "../api";
import { errorMessage } from "../format";
import { isWebUrl, parseMarkdown, type MarkdownBlock, type MarkdownInline } from "../markdownView";

const openLink = async (url: string) => {
  try {
    await api.chatOpenLink(url);
  } catch (error) {
    alert(errorMessage(error));
  }
};

const renderInline = (nodes: MarkdownInline[]): VNodeChild[] => nodes.map(node => {
  switch (node.type) {
    case "text":
      return node.text;
    case "break":
      return h("br");
    case "code":
      return h("code", { class: "markdown-code" }, node.text);
    case "strong":
      return h("strong", renderInline(node.children));
    case "em":
      return h("em", renderInline(node.children));
    case "del":
      return h("del", renderInline(node.children));
    case "link":
      if (!isWebUrl(node.href)) return h("span", renderInline(node.children));
      return h("a", {
        class: "markdown-link",
        href: node.href,
        title: node.href,
        onClick: (event: MouseEvent) => {
          event.preventDefault();
          void openLink(node.href);
        },
        onAuxclick: (event: MouseEvent) => event.preventDefault()
      }, renderInline(node.children));
  }
});

const renderBlock = (block: MarkdownBlock): VNodeChild => {
  switch (block.type) {
    case "heading":
      return h(`h${block.level}`, { class: "markdown-heading" }, renderInline(block.children));
    case "paragraph":
      return h("p", renderInline(block.children));
    case "code":
      return h("pre", { class: "markdown-codeblock" }, [h("code", block.text)]);
    case "quote":
      return h("blockquote", block.children.map(renderBlock));
    case "hr":
      return h("hr");
    case "list":
      return h(block.ordered ? "ol" : "ul", {
        start: block.ordered && block.start !== 1 ? block.start : undefined,
        class: { "is-task-list": block.items.some(item => item.checked !== null) }
      }, block.items.map(item => h("li", { class: { "is-task": item.checked !== null } }, [
        item.checked !== null
          ? h("input", { type: "checkbox", checked: item.checked, disabled: true, tabindex: -1, "aria-hidden": "true" })
          : null,
        ...item.children.map(renderBlock)
      ])));
    case "table":
      return h("div", { class: "markdown-table-wrap" }, [h("table", [
        h("thead", [h("tr", block.header.map((cell, column) =>
          h("th", { style: block.align[column] ? { textAlign: block.align[column] } : undefined }, renderInline(cell))))]),
        h("tbody", block.rows.map(row => h("tr", row.map((cell, column) =>
          h("td", { style: block.align[column] ? { textAlign: block.align[column] } : undefined }, renderInline(cell))))))
      ])]);
  }
};

export default defineComponent({
  name: "MarkdownView",
  props: {
    source: { type: String, default: "" },
    emptyText: { type: String, default: "" }
  },
  setup(props) {
    const blocks = computed(() => parseMarkdown(props.source));
    return () => h("div", { class: "markdown-view" }, blocks.value.length
      ? blocks.value.map(renderBlock)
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

.markdown-view h1.markdown-heading { font-size: 16px; }
.markdown-view h2.markdown-heading { font-size: 14.5px; }
.markdown-view h3.markdown-heading { font-size: 13.5px; }
.markdown-view h4.markdown-heading,
.markdown-view h5.markdown-heading,
.markdown-view h6.markdown-heading { font-size: 13px; }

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
  font-size: 12px;
  background: var(--bg-muted);
  border: 1px solid var(--border);
  border-radius: 5px;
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
  font-size: 12.5px;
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
