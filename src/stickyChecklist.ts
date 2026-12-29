import { isHistoryTransaction } from "@milkdown/kit/prose/history";
import { Fragment, type Node } from "@milkdown/kit/prose/model";
import { Plugin, Selection, TextSelection, type Transaction } from "@milkdown/kit/prose/state";
import { AttrStep, Mapping } from "@milkdown/kit/prose/transform";
import { $prose } from "@milkdown/kit/utils";

const LIST_NODES = new Set(["bullet_list", "ordered_list"]);
const LIST_ITEM = "list_item";

export interface ChecklistReorderItem {
  checked: boolean | null | undefined;
  /** 本次操作刚改过的勾选状态；未改动时为 undefined。 */
  toggledTo?: boolean;
}

/**
 * 重排同一列表内的勾选框项：未勾选的放前面，已勾选的沉到后面；
 * 刚勾选的排在已勾选末尾，刚取消勾选的排在未勾选末尾，其余保持原相对顺序。
 */
export function orderChecklistItems<T extends ChecklistReorderItem>(items: readonly T[]): T[] {
  const existingUnchecked: T[] = [];
  const newlyUnchecked: T[] = [];
  const existingChecked: T[] = [];
  const newlyChecked: T[] = [];

  for (const item of items) {
    if (item.checked === true) {
      if (item.toggledTo === true) newlyChecked.push(item);
      else existingChecked.push(item);
    } else {
      if (item.toggledTo === false) newlyUnchecked.push(item);
      else existingUnchecked.push(item);
    }
  }

  return [...existingUnchecked, ...newlyUnchecked, ...existingChecked, ...newlyChecked];
}

function toggledCheckPositions(transactions: readonly Transaction[], doc: Node): Map<number, boolean> {
  const mapping = new Mapping();
  transactions.forEach(tr => mapping.appendMapping(tr.mapping));
  const toggled = new Map<number, boolean>();
  let stepIndex = 0;

  for (const tr of transactions) {
    for (const step of tr.steps) {
      stepIndex += 1;
      if (step instanceof AttrStep && step.attr === "checked" && typeof step.value === "boolean") {
        const after = mapping.slice(stepIndex);
        const mapped = after.mapResult(step.pos, 1);
        if (mapped.deleted) continue;
        const node = doc.nodeAt(mapped.pos);
        if (node?.type.name === LIST_ITEM && node.attrs.checked === step.value) {
          toggled.set(mapped.pos, step.value);
        }
      }
    }
  }
  return toggled;
}

/** 自底向上递归重排包含已切换勾选状态的列表，未改动的子树保持原对象引用。 */
function reorderNode(node: Node, pos: number, toggled: ReadonlyMap<number, boolean>): Node {
  if (node.isLeaf || node.isTextblock) return node;

  const isList = LIST_NODES.has(node.type.name);
  let childChanged = false;
  let hasDirectToggle = false;
  const entries: Array<{ node: Node; checked: boolean | null | undefined; toggledTo?: boolean }> = [];

  node.forEach((child, offset) => {
    const childPos = (pos < 0 ? 0 : pos + 1) + offset;
    const nextChild = reorderNode(child, childPos, toggled);
    if (nextChild !== child) childChanged = true;
    const toggledTo = isList ? toggled.get(childPos) : undefined;
    if (toggledTo !== undefined) hasDirectToggle = true;
    entries.push({
      node: nextChild,
      checked: nextChild.type.name === LIST_ITEM ? (nextChild.attrs.checked as boolean | null | undefined) : null,
      toggledTo
    });
  });

  if (!childChanged && !hasDirectToggle) return node;

  const nextChildren = hasDirectToggle
    ? orderChecklistItems(entries).map(entry => entry.node)
    : entries.map(entry => entry.node);
  const nextContent = Fragment.fromArray(nextChildren);
  if (nextContent.eq(node.content)) return node;
  return node.copy(nextContent);
}

function replaceChangedBlocks(tr: Transaction, nextContent: Fragment): void {
  const original = tr.doc;
  let first = 0;
  let start = 0;
  let oldEnd = original.childCount;
  let newEnd = nextContent.childCount;
  let unchangedTail = 0;

  while (first < oldEnd && first < newEnd && original.child(first).eq(nextContent.child(first))) {
    start += original.child(first).nodeSize;
    first += 1;
  }
  while (oldEnd > first && newEnd > first && original.child(oldEnd - 1).eq(nextContent.child(newEnd - 1))) {
    unchangedTail += original.child(oldEnd - 1).nodeSize;
    oldEnd -= 1;
    newEnd -= 1;
  }
  tr.replaceWith(start, original.content.size - unchangedTail, nextContent.cut(start, nextContent.size - unchangedTail));
}

function findNodePos(doc: Node, target: Node): number | undefined {
  let found: number | undefined;
  doc.descendants((node, pos) => {
    if (node === target && found === undefined) {
      found = pos;
    }
    return found === undefined;
  });
  return found;
}

/**
 * 勾选框勾选后自动下沉（v3.2.30）：将重排附加到同一事务中，保存与撤销（Ctrl/Cmd+Z）都是一步操作。
 */
export const stickyChecklist = $prose(() => new Plugin({
  appendTransaction(transactions, _oldState, state) {
    if (transactions.some(isHistoryTransaction)) return null;
    const toggled = toggledCheckPositions(transactions, state.doc);
    if (!toggled.size) return null;

    const nextDoc = reorderNode(state.doc, -1, toggled);
    if (nextDoc === state.doc || nextDoc.content.eq(state.doc.content)) return null;

    const { selection } = state;
    const anchorParent = selection.$anchor.parent;
    const anchorOffset = selection.$anchor.parentOffset;
    const headParent = selection.$head.parent;
    const headOffset = selection.$head.parentOffset;

    const tr = state.tr;
    replaceChangedBlocks(tr, nextDoc.content);
    if (!tr.docChanged) return null;

    if (selection instanceof TextSelection) {
      const anchorNodePos = findNodePos(tr.doc, anchorParent);
      const headNodePos = findNodePos(tr.doc, headParent);
      if (anchorNodePos !== undefined && headNodePos !== undefined) {
        const anchor = Math.min(anchorNodePos + 1 + anchorOffset, tr.doc.content.size);
        const head = Math.min(headNodePos + 1 + headOffset, tr.doc.content.size);
        tr.setSelection(TextSelection.create(tr.doc, anchor, head));
        return tr;
      }
    }
    tr.setSelection(Selection.near(tr.doc.resolve(Math.min(selection.from, tr.doc.content.size))));
    return tr;
  }
}));
