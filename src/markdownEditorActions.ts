import { commandsCtx, editorViewCtx } from "@milkdown/kit/core";
import type { Ctx } from "@milkdown/kit/ctx";
import {
  blockquoteSchema,
  bulletListSchema,
  codeBlockSchema,
  headingSchema,
  hrSchema,
  listItemSchema,
  orderedListSchema,
  paragraphSchema,
  setBlockTypeCommand,
  toggleEmphasisCommand,
  toggleInlineCodeCommand,
  toggleStrongCommand,
  wrapInBlockTypeCommand
} from "@milkdown/kit/preset/commonmark";
import { toggleStrikethroughCommand } from "@milkdown/kit/preset/gfm";
import { NodeSelection, Selection, TextSelection, type EditorState } from "@milkdown/kit/prose/state";
import type { EditorView } from "@milkdown/kit/prose/view";

export type MarkdownInsertAction =
  | "task-list"
  | "bullet-list"
  | "ordered-list"
  | "heading-1"
  | "heading-2"
  | "heading-3"
  | "blockquote"
  | "code-block"
  | "hr"
  | "strong"
  | "emphasis"
  | "strike"
  | "inline-code";

export interface MarkdownMenuItem {
  action: MarkdownInsertAction;
  label: string;
  syntax: string;
}

export const MARKDOWN_BLOCK_MENU_ITEMS: readonly MarkdownMenuItem[] = [
  { action: "task-list", label: "勾选框", syntax: "- [ ]" },
  { action: "bullet-list", label: "无序列表", syntax: "-" },
  { action: "ordered-list", label: "有序列表", syntax: "1." },
  { action: "blockquote", label: "引用", syntax: ">" },
  { action: "code-block", label: "代码块", syntax: "```" },
  { action: "hr", label: "分割线", syntax: "---" }
];

export const MARKDOWN_HEADING_MENU_ITEMS: readonly MarkdownMenuItem[] = [
  { action: "heading-1", label: "一级标题", syntax: "H1" },
  { action: "heading-2", label: "二级标题", syntax: "H2" },
  { action: "heading-3", label: "三级标题", syntax: "H3" }
];

export const MARKDOWN_INLINE_MENU_ITEMS: readonly MarkdownMenuItem[] = [
  { action: "strong", label: "加粗", syntax: "B" },
  { action: "emphasis", label: "斜体", syntax: "I" },
  { action: "strike", label: "删除线", syntax: "S" },
  { action: "inline-code", label: "行内代码", syntax: "</>" }
];

interface EnclosingNode {
  depth: number;
  pos: number;
}

function findEnclosing(state: EditorState, nodeName: string): EnclosingNode | null {
  const { $from } = state.selection;
  for (let depth = $from.depth; depth >= 1; depth -= 1) {
    if ($from.node(depth).type.name === nodeName) {
      return { depth, pos: $from.before(depth) };
    }
  }
  return null;
}

function insertTaskItem(ctx: Ctx, view: EditorView) {
  const { state } = view;
  const listItemType = listItemSchema.type(ctx);
  const bulletListType = bulletListSchema.type(ctx);
  const paragraphType = paragraphSchema.type(ctx);
  const existingItem = findEnclosing(state, listItemType.name);

  if (existingItem) {
    const node = state.doc.nodeAt(existingItem.pos);
    if (node) {
      // 普通列表项直接转为未勾选任务项；已是任务项则在下方插入新的未勾选任务项。
      if (typeof node.attrs.checked !== "boolean") {
        view.dispatch(state.tr.setNodeAttribute(existingItem.pos, "checked", false).scrollIntoView());
        return;
      }
      const insertPos = existingItem.pos + node.nodeSize;
      const nextItem = listItemType.create({ checked: false }, paragraphType.create());
      const tr = state.tr.insert(insertPos, nextItem);
      tr.setSelection(TextSelection.near(tr.doc.resolve(insertPos + 2)));
      view.dispatch(tr.scrollIntoView());
      return;
    }
  }

  const commands = ctx.get(commandsCtx);
  const parent = state.selection.$from.parent;
  if (parent.type.name === codeBlockSchema.type(ctx).name) {
    const afterPos = state.selection.$from.after(state.selection.$from.depth);
    const list = bulletListType.create(null, listItemType.create({ checked: false }, paragraphType.create()));
    const tr = state.tr.insert(afterPos, list);
    tr.setSelection(TextSelection.near(tr.doc.resolve(afterPos + 3)));
    view.dispatch(tr.scrollIntoView());
    return;
  }

  // 标题等非段落块先转回段落，再包入任务列表，保留当前行文字。
  if (parent.type !== paragraphType) {
    commands.call(setBlockTypeCommand.key, { nodeType: paragraphType });
  }
  const wrapped = commands.call(wrapInBlockTypeCommand.key, {
    nodeType: listItemType,
    attrs: { checked: false }
  });
  if (!wrapped) {
    const afterPos = view.state.selection.$from.after(1);
    const list = bulletListType.create(null, listItemType.create({ checked: false }, paragraphType.create()));
    const tr = view.state.tr.insert(afterPos, list);
    tr.setSelection(TextSelection.near(tr.doc.resolve(afterPos + 3)));
    view.dispatch(tr.scrollIntoView());
  }
}

function insertList(ctx: Ctx, view: EditorView, kind: "bullet" | "ordered") {
  const { state } = view;
  const listItemType = listItemSchema.type(ctx);
  const bulletListType = bulletListSchema.type(ctx);
  const orderedListType = orderedListSchema.type(ctx);
  const paragraphType = paragraphSchema.type(ctx);
  const targetListType = kind === "bullet" ? bulletListType : orderedListType;
  const existingItem = findEnclosing(state, listItemType.name);

  if (existingItem) {
    const itemNode = state.doc.nodeAt(existingItem.pos);
    const listDepth = existingItem.depth - 1;
    const listNode = listDepth >= 1 ? state.selection.$from.node(listDepth) : null;
    if (itemNode && listNode) {
      const tr = state.tr;
      if (typeof itemNode.attrs.checked === "boolean") {
        tr.setNodeAttribute(existingItem.pos, "checked", null);
      }
      if (listNode.type !== targetListType) {
        tr.setNodeMarkup(state.selection.$from.before(listDepth), targetListType);
      }
      if (tr.docChanged) {
        view.dispatch(tr.scrollIntoView());
      }
      return;
    }
  }

  const commands = ctx.get(commandsCtx);
  const parent = state.selection.$from.parent;
  if (parent.type.name === codeBlockSchema.type(ctx).name) {
    const afterPos = state.selection.$from.after(state.selection.$from.depth);
    const list = targetListType.create(null, listItemType.create(null, paragraphType.create()));
    const tr = state.tr.insert(afterPos, list);
    tr.setSelection(TextSelection.near(tr.doc.resolve(afterPos + 3)));
    view.dispatch(tr.scrollIntoView());
    return;
  }

  if (parent.type !== paragraphType) {
    commands.call(setBlockTypeCommand.key, { nodeType: paragraphType });
  }
  commands.call(wrapInBlockTypeCommand.key, { nodeType: targetListType });
}

function toggleHeading(ctx: Ctx, view: EditorView, level: 1 | 2 | 3) {
  const commands = ctx.get(commandsCtx);
  const headingType = headingSchema.type(ctx);
  const paragraphType = paragraphSchema.type(ctx);
  const parent = view.state.selection.$from.parent;
  if (parent.type === headingType && parent.attrs.level === level) {
    commands.call(setBlockTypeCommand.key, { nodeType: paragraphType });
    return;
  }
  commands.call(setBlockTypeCommand.key, { nodeType: headingType, attrs: { level } });
}

function insertDivider(ctx: Ctx, view: EditorView) {
  const hrType = hrSchema.type(ctx);
  const paragraphType = paragraphSchema.type(ctx);
  const { state } = view;
  const { $from } = state.selection;
  const insertPos = $from.depth >= 1 ? $from.after(1) : state.doc.content.size;
  const tr = state.tr.insert(insertPos, [hrType.create(), paragraphType.create()]);
  tr.setSelection(TextSelection.near(tr.doc.resolve(insertPos + 2)));
  view.dispatch(tr.scrollIntoView());
}

function insertCodeBlock(ctx: Ctx, view: EditorView) {
  const codeBlockType = codeBlockSchema.type(ctx);
  const commands = ctx.get(commandsCtx);
  const { state } = view;
  if (state.selection.$from.parent.type === codeBlockType) return;
  const changed = commands.call(setBlockTypeCommand.key, { nodeType: codeBlockType });
  if (!changed) {
    const afterPos = state.selection.$from.depth >= 1 ? state.selection.$from.after(1) : state.doc.content.size;
    const tr = state.tr.insert(afterPos, codeBlockType.create());
    tr.setSelection(TextSelection.near(tr.doc.resolve(afterPos + 1)));
    view.dispatch(tr.scrollIntoView());
  }
}

export function runMarkdownAction(ctx: Ctx, action: MarkdownInsertAction): void {
  const view = ctx.get(editorViewCtx);
  const commands = ctx.get(commandsCtx);
  switch (action) {
    case "task-list":
      insertTaskItem(ctx, view);
      break;
    case "bullet-list":
      insertList(ctx, view, "bullet");
      break;
    case "ordered-list":
      insertList(ctx, view, "ordered");
      break;
    case "heading-1":
      toggleHeading(ctx, view, 1);
      break;
    case "heading-2":
      toggleHeading(ctx, view, 2);
      break;
    case "heading-3":
      toggleHeading(ctx, view, 3);
      break;
    case "blockquote":
      commands.call(wrapInBlockTypeCommand.key, { nodeType: blockquoteSchema.type(ctx) });
      break;
    case "code-block":
      insertCodeBlock(ctx, view);
      break;
    case "hr":
      insertDivider(ctx, view);
      break;
    case "strong":
      commands.call(toggleStrongCommand.key);
      break;
    case "emphasis":
      commands.call(toggleEmphasisCommand.key);
      break;
    case "strike":
      commands.call(toggleStrikethroughCommand.key);
      break;
    case "inline-code":
      commands.call(toggleInlineCodeCommand.key);
      break;
  }
  view.focus();
}

/** 右键点击编辑器时：若点击位置不在现有文字选区内，将光标移到点击位置。 */
export function placeCaretAtContextMenu(view: EditorView, clientX: number, clientY: number): void {
  const { selection } = view.state;
  const coords = view.posAtCoords({ left: clientX, top: clientY });
  if (!coords) return;
  const hasRange = !selection.empty && !(selection instanceof NodeSelection);
  if (hasRange && coords.pos >= selection.from && coords.pos <= selection.to) {
    return;
  }
  const resolved = view.state.doc.resolve(coords.pos);
  const next = Selection.near(resolved);
  view.dispatch(view.state.tr.setSelection(next));
}
