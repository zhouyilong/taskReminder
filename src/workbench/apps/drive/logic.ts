// 微盘的纯函数（v3.2.18）：目录树、排序、搜索、图标分类与用量文案。
import { fileExtension, formatFileSize, isImageName } from "../../../chat";
import type { DriveNode, DriveSpace } from "./types";

export type SortKey = "name" | "time" | "size";
export const SORT_LABELS: Record<SortKey, string> = { time: "最近更新", name: "名称", size: "大小" };

/** 一次最多操作多少项，与服务端 `MAX_BATCH` 一致。 */
export const MAX_BATCH = 100;

const collator = new Intl.Collator("zh-Hans-CN", { numeric: true, sensitivity: "base" });

/** 文件夹在前；其余按所选方式排序，相同时按名称。 */
export const sortNodes = <T extends Pick<DriveNode, "kind" | "name" | "size" | "updatedAt">>(nodes: readonly T[], key: SortKey) =>
  [...nodes].sort((a, b) => {
    if (a.kind !== b.kind) return a.kind === "folder" ? -1 : 1;
    const byName = collator.compare(a.name, b.name);
    if (key === "time") return b.updatedAt.localeCompare(a.updatedAt) || byName;
    if (key === "size" && a.kind === "file") return b.size - a.size || byName;
    return byName;
  });

export const childrenOf = (nodes: readonly DriveNode[], parentId: string | null) =>
  nodes.filter(node => (node.parentId ?? null) === parentId);

/** 从根到某个文件夹的路径；文件夹不存在（被别人删掉）时为空。 */
export const folderPath = (nodes: readonly DriveNode[], folderId: string | null): DriveNode[] => {
  const byId = new Map(nodes.map(node => [node.id, node]));
  const path: DriveNode[] = [];
  let current = folderId ? byId.get(folderId) : undefined;
  while (current && !path.includes(current)) {
    path.unshift(current);
    current = current.parentId ? byId.get(current.parentId) : undefined;
  }
  return path;
};

/** 某些项连同全部下级的 ID（移动时不能选它们当目标）。 */
export const withDescendants = (nodes: readonly DriveNode[], ids: readonly string[]) => {
  const found = new Set(ids);
  let grew = true;
  while (grew) {
    grew = false;
    for (const node of nodes) {
      if (node.parentId && found.has(node.parentId) && !found.has(node.id)) {
        found.add(node.id);
        grew = true;
      }
    }
  }
  return found;
};

/** 按名称搜索整个微盘：多个词须同时包含。 */
export const searchNodes = (nodes: readonly DriveNode[], keyword: string) => {
  const words = keyword.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return [];
  return nodes.filter(node => {
    const name = node.name.toLowerCase();
    return words.every(word => name.includes(word));
  });
};

/** 文件夹里有多少个文件（含下级）。 */
export const folderFileCounts = (nodes: readonly DriveNode[]) => {
  const parents = new Map(nodes.map(node => [node.id, node.parentId ?? null]));
  const counts = new Map<string, number>();
  for (const node of nodes) {
    if (node.kind !== "file") continue;
    const seen = new Set<string>();
    let parent = node.parentId ?? null;
    while (parent && !seen.has(parent)) {
      seen.add(parent);
      counts.set(parent, (counts.get(parent) ?? 0) + 1);
      parent = parents.get(parent) ?? null;
    }
  }
  return counts;
};

/** 能否显示缩略图与预览：以服务端按文件头判定的类型为准。 */
export const isImageNode = (node: DriveNode) =>
  Boolean(node.file?.available && node.file.mime.startsWith("image/"));

const TONES: [string, readonly string[]][] = [
  ["rose", ["pdf"]],
  ["blue", ["doc", "docx", "rtf", "odt", "pages"]],
  ["green", ["xls", "xlsx", "csv", "ods", "numbers"]],
  ["orange", ["ppt", "pptx", "odp", "key"]],
  ["amber", ["zip", "rar", "7z", "tar", "gz"]],
  ["violet", ["mp4", "mov", "avi", "mkv", "mp3", "wav", "m4a", "flac"]]
];

/** 文件图标的颜色（对应 `--app-<色>-bg` 令牌）。 */
export const fileTone = (name: string) => {
  if (isImageName(name)) return "cyan";
  const extension = fileExtension(name);
  return TONES.find(([, list]) => list.includes(extension))?.[0] ?? "slate";
};

export const fileBadge = (name: string) => (fileExtension(name) || "文件").slice(0, 4).toUpperCase();

const formatSize = (bytes: number) =>
  bytes >= 1024 ** 3 ? `${(bytes / 1024 ** 3).toFixed(bytes % 1024 ** 3 ? 1 : 0)} GB` : formatFileSize(bytes);

export const usageText = (space: Pick<DriveSpace, "usedBytes" | "quotaBytes">) =>
  space.quotaBytes > 0
    ? `已用 ${formatSize(space.usedBytes)} / ${formatSize(space.quotaBytes)}`
    : `已用 ${formatSize(space.usedBytes)}`;

export const usageRatio = (space: Pick<DriveSpace, "usedBytes" | "quotaBytes">) =>
  space.quotaBytes > 0 ? Math.min(1, space.usedBytes / space.quotaBytes) : 0;

/** 名称输入的即时校验，规则与服务端 `validate_node_name` 一致；合法时返回空字符串。 */
export const nameError = (raw: string) => {
  const name = raw.trim();
  if (!name || /^\.+$/.test(name)) return "请输入名称";
  if (Array.from(name).length > 120) return "名称不能超过 120 个字";
  // eslint-disable-next-line no-control-regex
  if (/[/\\:*?"<>|\u0000-\u001f\u007f-\u009f]/.test(name)) return '名称不能包含 / \\ : * ? " < > |';
  return "";
};

/** 重命名时默认选中主名，不含扩展名。 */
export const stemLength = (node: Pick<DriveNode, "kind" | "name">) => {
  const extension = node.kind === "file" ? fileExtension(node.name) : "";
  return extension ? node.name.length - extension.length - 1 : node.name.length;
};

/** 分批执行（一次最多 {@link MAX_BATCH} 项）。 */
export const inBatches = async <T>(items: readonly T[], run: (batch: T[]) => Promise<unknown>) => {
  for (let index = 0; index < items.length; index += MAX_BATCH) await run(items.slice(index, index + MAX_BATCH));
};
