# 阅读成长接口说明（手机端对接，v3.2.14）

桌面端的阅读成长全部经下面这些接口完成，手机 App 可以直接调用。数据只存云端；字段与校验以 `crates/core/src/reading.rs` 为准，接口实现在 `server/src/routes/reading/`。改接口时同步更新本文。

## 基本约定

- 前缀 `/api/v1/reading`，都要 `Authorization: Bearer <访问令牌>`（与其他接口相同的登录与续期方式）。
- 先看健康接口 `GET /api/v1/health`：`readingFeatures` 含 `reading.core` 才可用。
- JSON 字段一律 camelCase；时间为 UTC 的 RFC 3339，日期为 `YYYY-MM-DD`。
- 不是该读者的管理人时一律返回 404（不暴露读者是否存在）；只有所有人能做的操作返回 403；关闭阅读成长时所有接口返回 403。
- 错误体 `{ "code": "...", "message": "中文原因" }`，可直接展示 `message`。
- 新建读者、书、计划与记录时由客户端生成 ID（UUID），重复提交同一个 ID 视为同一次。
- 书 / 计划 / 记录的写接口返回 `{ version }`（读者的新版本号），客户端据此判断是否需要重新拉取快照。

## 概念

- **读者**：计划与记录都属于某个读者。`kind = self` 为账号本人（每个账号一个，首次 `GET /readers` 时创建）；`kind = managed` 为代管读者（孩子等没有账号的人）。
- **管理人**：`role = owner`（所有人：代管读者的创建者，本人读者就是本人）与 `manager`（共同管理人）。所有管理人都能增删改书、计划和记录（记录只有记录人或所有人能改删）；只有所有人能改读者信息、邀请或移除管理人、删除代管读者。
- **邀请**：`kind = manage`（所有人邀请对方共同管理这个读者）与 `plan_for`（请求为对方制定计划，对方同意后发起人成为对方本人读者的共同管理人）。需要同意的一方总是 `toUserId`；7 天过期。

## 读者、管理人与邀请

| 接口 | 说明 |
|---|---|
| `GET /readers` | `{ readers, invites, sent }`：我能管理的读者（本人在前）、收到的待处理邀请、我发出还在等待的 `plan_for` 请求 |
| `POST /readers` | 添加代管读者 `{ id, name, color?, birthYear? }`（每人最多管理 10 位读者，含自己） |
| `PATCH /readers/{id}` | `{ name?, color?, birthYear? }`（所有人；`birthYear: null` 清除） |
| `DELETE /readers/{id}` | 删除代管读者及其全部数据（所有人；本人读者不能删） |
| `GET /users?q=&readerId=` | 搜索用户（至少 2 个字，最多 20 个）。带 `readerId` 时标出已是管理人 / 已邀请；不带时标出我已在为其制定计划 / 已发请求的人 |
| `POST /readers/{id}/invites` | 邀请共同管理 `{ userIds }`（所有人；每位读者最多 5 名共同管理人，含待接受的邀请） |
| `POST /plan-requests` | 请求为对方制定计划 `{ userId }`；已有待处理请求时返回原请求，已在管理时 409 |
| `POST /invites/{id}/accept` · `POST /invites/{id}/decline` | 被邀请 / 被请求的一方同意（返回该读者）或拒绝 |
| `DELETE /invites/{id}` | 发起人撤回（共同管理邀请也可由读者所有人撤回） |
| `DELETE /readers/{id}/managers/{userId}` | 所有人移除共同管理人，或共同管理人自己退出 |

`color` 取 `green` / `blue` / `violet` / `amber` / `rose` / `cyan` / `orange` / `slate`。

## 快照与记录

| 接口 | 说明 |
|---|---|
| `GET /readers/{id}/snapshot` | `{ reader, managers, invites, books, plans, logs, logsSince, activities }`：全部书与计划、`logsSince` 以来（约 400 天）的记录（日期倒序）、该读者待处理的邀请、最近 30 条动态 |
| `GET /readers/{id}/logs?year=2025` | 某一年的全部记录（年度统计用） |

## 书架

| 接口 | 说明 |
|---|---|
| `POST /readers/{id}/books` | `{ id, title, author?, totalPages?, category?, status?, startedOn?, finishedOn?, rating?, review?, cover? }`（每位读者最多 2000 本） |
| `PATCH /readers/{id}/books/{bookId}` | 只改提交的字段；`totalPages` / `startedOn` / `finishedOn` / `rating` / `cover` 传 `null` 清除 |
| `DELETE /readers/{id}/books/{bookId}` | 删除（阅读记录保留书名） |

- `category`：`picture` 绘本 / `children` 童书 / `literature` 文学 / `science` 科普 / `history` 历史 / `social` 社科 / `growth` 成长 / `language` 外语 / `study` 教辅 / `other` 其他。
- `status`：`want` 想读 / `reading` 在读 / `finished` 读完 / `abandoned` 放弃。改成在读、读完而没给日期时服务端填今天。
- `cover`：`{ sha256, thumb }`，先经下面的文件接口上传。

## 计划

| 接口 | 说明 |
|---|---|
| `POST /readers/{id}/plans` | `{ id, title, period, startDate, endDate, dailyMinutes?, weeklyDays?, books: [{ bookId, due? }], note? }` |
| `PATCH /readers/{id}/plans/{planId}` | 只改提交的字段；`books` 整体替换；`dailyMinutes` / `weeklyDays` 传 `null` 清除 |
| `DELETE /readers/{id}/plans/{planId}` | 删除（记录不受影响） |

`period`：`week` / `month` / `custom`；跨度最长 366 天；书目最多 100 本且必须在该读者的书架上。进度（书目、天数、时长、超前 / 落后）由客户端按记录计算，规则见 `src/workbench/apps/reading/logic.ts::planProgress`。

## 阅读记录

| 接口 | 说明 |
|---|---|
| `POST /readers/{id}/logs` | `{ id, bookId?, readOn, minutes, pageTo?, note?, together?, finishBook? }` |
| `PATCH /readers/{id}/logs/{logId}` | `{ bookId?, readOn?, minutes?, pageTo?, note?, together? }`（记录人或所有人） |
| `DELETE /readers/{id}/logs/{logId}` | 记录人或所有人 |

- `minutes` 1–600；新建时 `readOn` 不早于 30 天前、不晚于明天（业务时区）；同一天最多 20 条。
- 带 `bookId` 时：书原来是“想读”会自动改为“在读”；`finishBook: true` 时书改为“读完”，读完日期 = `readOn`。`pageTo` 不能超过书的总页数。

## 封面文件

| 接口 | 说明 |
|---|---|
| `POST /files/lookup` | `{ sha256, size }`：服务端已有同一内容时返回 200（秒传），否则 404 |
| `POST /files` | multipart：`sha256`（必填，须与内容一致）+ `file`；只收 WebP / JPEG / PNG，单张 ≤ 2 MB |
| `GET /readers/{id}/files/{sha256}` | 下载（该读者须有书引用此文件） |

建议与桌面端一致：上传前重新编码，大图长边 ≤ 1280 px（约 200 KB 内）、缩略图长边 240 px，各上传一份。未被引用超过 24 小时的文件会被清理。

## 实时通知

事件流 `GET /api/v1/sync/events` 上的 `event: reading`，`data` 为 `{ readerId, version, kind }`：

- `data`：书、计划或记录有改动 → 本地版本号小于 `version` 时重新拉取该读者快照；
- `managers`：管理人、邀请或读者信息变化 → 重新拉取读者列表与快照；
- `invite`：收到或处理了邀请（`readerId` 为空）→ 重新拉取读者列表；
- `removed`：不再能管理该读者（被移除或读者被删除）。

断线重连后应重新拉取读者列表与当前读者的快照。
