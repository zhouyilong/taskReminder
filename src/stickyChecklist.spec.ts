import { describe, expect, it } from "vitest";
import { orderChecklistItems, type ChecklistReorderItem } from "./stickyChecklist";

interface Entry extends ChecklistReorderItem {
  id: string;
}

const ids = (items: readonly Entry[]) => items.map(item => item.id);

describe("orderChecklistItems", () => {
  it("勾选一项后自动下沉到列表末尾，未勾选项保持在前", () => {
    const items: Entry[] = [
      { id: "a", checked: true, toggledTo: true },
      { id: "b", checked: false },
      { id: "c", checked: false }
    ];
    expect(ids(orderChecklistItems(items))).toEqual(["b", "c", "a"]);
  });

  it("已有已勾选项时，新勾选的项沉到所有已勾选项之后", () => {
    const items: Entry[] = [
      { id: "a", checked: true, toggledTo: true },
      { id: "b", checked: false },
      { id: "d", checked: true }
    ];
    expect(ids(orderChecklistItems(items))).toEqual(["b", "d", "a"]);
  });

  it("原本混排时勾选，所有未勾选项移到前面，已勾选项留在后面", () => {
    const items: Entry[] = [
      { id: "x", checked: true },
      { id: "a", checked: true, toggledTo: true },
      { id: "b", checked: false }
    ];
    expect(ids(orderChecklistItems(items))).toEqual(["b", "x", "a"]);
  });

  it("取消勾选时回到未勾选项末尾，已勾选项仍在后面", () => {
    const items: Entry[] = [
      { id: "b", checked: false },
      { id: "d", checked: true },
      { id: "a", checked: false, toggledTo: false }
    ];
    expect(ids(orderChecklistItems(items))).toEqual(["b", "a", "d"]);
  });

  it("列表内混有普通列表项时，普通项与未勾选项一起留在前面", () => {
    const items: Entry[] = [
      { id: "note", checked: null },
      { id: "a", checked: true, toggledTo: true },
      { id: "b", checked: false }
    ];
    expect(ids(orderChecklistItems(items))).toEqual(["note", "b", "a"]);
  });
});
