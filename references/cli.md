# stop-slop 命令行参考

[返回首页](../README.md) · [起草前的提示](#起草前的提示) · [聊天检查](#试一下私聊检查) · [文章和旁白](#检查文章改稿和视频旁白)

## 安装和升级

只用写作技能可以跳过这一节。检测器在本机读取指定的文本，输出候选问题，不改原文。`detect` 不会自行读取个人偏好或连接聊天软件。下文的相对路径从仓库根目录算起。

[GitHub Releases](https://github.com/leeguooooo/stop-slop-zh/releases) 提供 Apple Silicon 和 Intel 两种 macOS 预编译包。安装最新版本：

```bash
curl -fsSL https://raw.githubusercontent.com/leeguooooo/stop-slop-zh/main/install.sh | sh
stop-slop --version
```

默认安装到 `~/.local/bin`。如果版本不对，运行 `command -v stop-slop` 检查路径。安装脚本支持 `STOP_SLOP_INSTALL_DIR` 和 `STOP_SLOP_VERSION`。

这行命令会下载并运行本仓库 `main` 分支上的 [install.sh](../install.sh)。脚本从 GitHub Release 取最新版的压缩包，核对 sha256，把 `stop-slop` 一个文件放进 `~/.local/bin`。它不用管理员权限，不改 shell 配置，也不改 Claude Code 的设置（除非你加上 `STOP_SLOP_HOOK=1`）。卸载时删掉 `~/.local/bin/stop-slop`，装过发送前提醒的先运行 `stop-slop hook uninstall`。

### 手动安装和核对

不想直接运行网上的脚本，可以自己下载。Intel 的 Mac 把 `aarch64` 换成 `x86_64`，要固定版本就把 `latest/download` 换成 `download/v1.29.1` 这样的版本号。

```bash
f=stop-slop-aarch64-apple-darwin.tar.gz
curl -fLO "https://github.com/leeguooooo/stop-slop-zh/releases/latest/download/$f"
curl -fLO "https://github.com/leeguooooo/stop-slop-zh/releases/latest/download/$f.sha256"
shasum -a 256 -c "$f.sha256"
gh attestation verify "$f" --repo leeguooooo/stop-slop-zh
tar -xzf "$f" && mkdir -p ~/.local/bin && mv stop-slop ~/.local/bin/
```

校验和跟程序放在同一处，只能说明下载没有出错。`gh attestation verify` 查的是 GitHub 的构建证明，确认压缩包由本仓库的发布流程构建，需要装好并登录 [gh](https://cli.github.com)。v1.29.1 起的版本才有构建证明，更早的会查不到。

其他平台可以在安装 Rust 并下载本仓库后，从仓库根目录运行 `cargo install --path cli --locked`。

## 起草前的提示

```bash
stop-slop brief --proactive
printf '%s' '这个版本已经发了吗？' | stop-slop brief -
stop-slop brief --conversation - <<'JSON'
{"messages":[{"role":"peer","text":"帮我导出这周数据"},{"role":"owner","text":"周末也要么"},{"role":"peer","text":"也要"}]}
JSON
```

主动联系用第一条。只有对方的问题时用第二条。有同一话题的上下文时用第三条，按时间先后传入，`owner` 表示本人，`peer` 表示对方。群聊加 `"group":true`，主动跟进加 `"proactive":true`。最多参考最近 32 条非空消息。命令只输出一条固定提示，不回显输入。把提示连同原问题交给模型，保留不回复的选项。

`brief` 的输入是对话，`detect` 的输入是草稿。下面的 `--context` 只用于后者。

## 发送前提醒（可选，Claude Code）

agent 有时没加载本 Skill 就把中文发出去了。装上这个钩子，它要往飞书或 GitHub 发中文、会话里又没加载过本 Skill 时，会被拦一次，提示先加载：

```bash
stop-slop hook install     # 改 ~/.claude/settings.json，原文件留一份备份
stop-slop hook uninstall   # 只去掉这个钩子，别的设置不动
```

默认不装。助手只在用户明确要求时才运行 `hook install`，不自己装。

安装时一起装：`curl -fsSL https://raw.githubusercontent.com/leeguooooo/stop-slop-zh/main/install.sh | STOP_SLOP_HOOK=1 sh`。每个会话最多拦一次。钩子只在本机看命令和会话记录，不联网。

Claude Code 用户可选用 [本地回复检查](../scripts/reply_check.py)。在 Bash 的 PreToolUse 中运行 `python3 -I ~/.agents/skills/stop-slop-zh/scripts/reply_check.py`，按实际安装位置调整。可在末尾传入检测器路径，默认使用 PATH 里的 stop-slop，需 v1.25.0 以上。脚本只读本会话记录末尾 4 MB，按回复目标找原话，检查独立执行的 Shikigami 飞书文本回复和带回复目标的群消息。仅拦 IM20 到 IM23。未找到原话、工具不可用或从其他入口发送时不能保证检查。脚本不联网，不执行发送命令，也不修改个人偏好。

## 试一下私聊检查

从 v1.9.0 起，`--chat` 额外检查消息首行。每个文件放一条消息：

```bash
printf '小林，两条都定了：\n\n先用旧表，导出你来改。\n' > before.txt
printf '先用旧表，导出你来改。\n' > after.txt
stop-slop detect before.txt --chat --json
stop-slop detect after.txt --chat --json
```

查看 `items` 中 `id` 为 `IM1` 的项。第一条的 `flagged` 是 `true`，第二条是 `false`。去掉 `--chat` 就不会启用 IM1。它能提示你检查「先宣布结论」这类开头，无法判断后文有没有重复对方刚说过的话。

从 v1.11.0 起，`--chat` 还会启用 IM2。一条消息超过 40 个汉字，并且例外（“只有一种”“除非”）、补充（“另外”“此外”）、收尾指令（“就行”“即可”）和代码标识（`reroll_reason`）里出现了至少三类，就提示这条回复可能讲成了规则说明。群聊和私聊都适用。单独出现“另外”或“就行”不报。IM2 只看这一条消息，判断不了对方问了什么、前面有没有人答过。命中后对照上文删掉没人问的部分。对方要完整步骤时保留。

**需要在发送前拦截？** 必须在发送工具里另接检查。技能要求助手拟稿前读过偏好、发送前按偏好核对，但安装技能或运行检测器都不会自动注册发送钩子。接入时先用[下面的命令](#钩子怎么判断偏好读过没有)确认偏好读过，再检查草稿。测试时把命令作为数据传给钩子，不执行发送命令。

### 钩子怎么判断偏好读过没有

只支持 Claude Code。在发送钩子里把收到的 JSON 原样传进来：

```bash
stop-slop prefs check --hook --text "$正文" ~/.config/stop-slop-zh/chat-style.md < hook.json
```

| 退出码 | 意思 | 钩子怎么做 |
| --- | --- | --- |
| 0 | 当前版本的全文还在模型的上下文里，或者 `--text` 只是“我看下”这类应声 | 不用重读，继续查草稿 |
| 1 | 没读过，或者文件改过 | 拦下，把输出里的 `reason` 原样交给模型 |
| 2 | 判断不了，比如旧版 Claude Code 没有请求日志 | 按没读过处理，用钩子原来的办法检查 |

标准输出是一行 JSON。`files` 里每个文件有 `state`：`read` 读过，`changed` 改过，`unread` 没读过。`since` 是从哪次请求起看得到当前版本，这之前写的草稿要重拟。偏好文件可以传多个，路径用 `python3 scripts/personal_mode.py status` 查。

文件改过时，`reason` 里直接带改动的几行，模型看过再重拟就算读过。改动太大，或者上次不是用 Read 工具完整读的、找不到旧版本可比，就要求重读全文。

判断依据是会话记录里的请求日志，它记着每次发给模型的消息清单。偏好全文所在的那条消息还在清单里才算读过，所以中间来多少条新消息都不影响，压缩、回退或清掉旧的工具结果以后会要求重读。脚本里读了但没把正文返回给模型的、只看到一部分的、和草稿写在同一批里的，都不算。这份日志没有公开的格式说明，格式变了会返回 2，不会误判成读过。

不在钩子里时，用 `--session 会话ID` 或 `--transcript 会话记录` 代替 `--hook`，比如唤醒会话前看要不要附上偏好全文。命令只读本机文件，不联网，也不另存偏好内容。

### 对照最近的回复

```bash
printf '["上线后再告诉你","我在那条下面回你"]' | stop-slop detect draft.txt --chat --history - --json
```

`--history` 接受 JSON 字符串数组文件或标准输入。调用方只提供同一群中本人已发的消息，按从旧到新排列，不含当前草稿。检测器只取最后十条。IM3 在至少两条历史消息和当前草稿都预告后续回复时提示。只报告草稿命中处，不输出历史原文。

IM4 检查内部任务流转和答题式开场，IM5 检查长进度消息是否夹带多项验证细节，也会提示包含多个标识符的长篇查库、查日志回复。它们都是编辑提示，不能靠字数判断对方是否要求完整说明。检测器不会主动拉群消息，也不判定谁有权发送。

### 对照原问题和被拦的初稿

对方问「地址改过吗」，查到地址没变，怀疑缓存有问题。只回「地址没变」就能回答。若需要说原因，保留「可能」；检测器提示句式重复并不能证明缓存出了问题。

```bash
printf '地址没变，缓存一直没刷新。\n' > reply.txt
printf '%s' '{"question":"地址改过吗","previous":"地址没变，缓存可能没刷新。"}' | stop-slop detect reply.txt --chat --context - --json
```

- IM6 比较原稿和新稿中相似的分句，提示可能丢失的推测限定。上例触发 IM6。要保留最早的草稿，别每次重试都拿上一版覆盖它。
- IM7 结合原问题提示额外的字段说明、操作教程和排查流水。明确索要细节的问题按实际范围答。
- IM8 提示从有限记录直接得出绝对结论的写法，单条消息也可以检查。

### 和群里前后几条放在一起看

每条单独检查都通过，连着看还是像 AI，多半是比别人长出几倍，或者每条都一个写法。把其他人最近的消息放进 `others`：

```bash
printf '%s' '{"others":["好的","我看下","线上还有吗","测试环境可以了","行"]}' | stop-slop detect reply.txt --chat --context - --json
```

- IM9 至少要有五条别人的消息。草稿超过 60 字并且是中位数的四倍以上时提示，链接不算字数。字数不多但分了三段以上，而别人都只发一段时也提示。
- IM10 用 `--history` 里本人最近十条比较。二十字以上的消息里已有两条同样的开头、结尾，或都分成三段以上，这次又一样时提示。
- IM11 对照 `previous`，列出上一稿有、这一稿没了的事项，例如「比上一稿少了：清旧门禁卡」。除清单和顿号列举外，也提示换新后交付的承诺是否被改成只剩交付。其他关键说法可以用 `required_terms` 指定。

- IM12 提示评价开场后马上转成工作追问或指派。独立的祝贺不触发。
- IM13 提示聊天追问里出现三个以上数字月日。改成自然日期时复核每一天，精确对账按需要保留原格式。
- IM14 检查联系提醒是否已在同一会话里反复出现。可选 `own` 传入从旧到新的本人历史，仅取最后 30 条，不含草稿。没有提供时沿用 `--history`。历史不足时不猜测。

助手在起草前先读适用的个人模式和聊天偏好。检测器只检查传入的文本，没有能力判断作者当时是否真的高兴或着急。宿主要验证读取顺序，可以用 `stop-slop prefs check`。

- IM15 对照原问题、其他人的近期消息和可选的 `sources`（同一事项的简短证据说明），提示限定范围或推测可能在汇总时丢失。
- IM16 对照本人历史 `own` 和可选的 `assignments`（尚未完成的事项），提醒先查负责人再派工。追加范围或确需独立复核时，应写明原因。
- 两个可选字段均为字符串数组。只给当前问题需要的脱敏摘要。检测器不联网、不管理任务，也不能判定事实真伪。近似文本可能误报，换个说法也可能漏报。

IM19 用 `question` 里的对方原话检查一类重复提醒。对方已表示等通知，草稿又承诺通知并要求暂停时，提示复核。它不能判断双方是否真的达成约定。遇到新风险或必须确认的限制，保留提醒。没有上下文或向用户汇报时不触发。

在 `--chat --context` 的 JSON 里可以指定 `audience`。给用户汇报用 `report`，代写消息用 `message`。把实际读者的问题放在 `question`。IM17 提示简短进度问题后面堆了多节清单，IM18 提示只问状态却追加教程。没有问题时不猜意图，明确要求步骤或明细时保留。未指定读者时沿用消息模式。两项都只是提示，不能据此删掉未验项、风险或真实分工。

`--context` 接受一个 JSON 文件或标准输入，`question`、`previous` 均为可选字符串，`others` 是可选的字符串数组。一次只检查一份草稿。和 `--history` 同用时只有一个参数可以读标准输入。上下文来自调用方，不会自动抓取群聊。报告可能包含草稿片段或上一稿遗漏的事项，请先脱敏。匹配只是文字线索，不能核实业务事实，也不能保证发现所有语义变化。

IM20 至 IM23 分别提示求助变派工、版本追问变发布说明、核对差异时顺手排期、单项修改后附加验收任务。需要 `question`。对方明确要交接时，把这项要求也传进去。

IM24 至 IM29 只供复核，级别为 H。JSON 看 `count`，`flagged` 保持 false。依次检查把请求原样问回去、交付细节过多、重复确认、代词过密、重复分工和反复报进度。上下文不全时可能漏报。不要按提示数量机械删句子。

IM30 提示用单个换行连着排五行以上、几乎每行都是一个完整意思的消息。只提醒，级别为 H。带具体时间的经过、步骤和提问一般不报，但检测器只看得出排法，正常的交接和反馈也常命中，读一遍再决定改不改。

### 看清哪些没检查

缺上下文没法查的规则，报告单独列在「没检查」，写明缺哪个参数，不算进「无命中」：

```text
没检查（缺上下文，不代表没问题）：
  缺 others（至少 5 条，现在 0 条）：比群里的人长出几倍
  缺 previous：推测可能被改成定论
```

JSON 里这些项的 `count` 也是 0，多一个 `unchecked` 字段，内容是缺的参数。和指定的 `audience` 不符的规则列在「不适用」，JSON 里是 `"not_applicable": true`。发群消息前至少补上 `others` 和 `question`。

### 保留关键事项

检测器可以额外核对必须提到的说法。比如新样张要先盖章再寄出，把下面的 JSON 存为 `context.json`，再运行 `stop-slop detect reply.txt --chat --context context.json`。

```json
{
  "required_terms": [["新样张", "新版样张"], ["盖章", "盖好章"], ["寄出", "寄给"]]
}
```

每组至少出现一种写法，按字面连续匹配。漏掉时 IM11 报组号。只提供必要的非敏感短语。它无法判断动作顺序和肯定否定，例如“没盖章”也含有“盖章”。换了说法时要核对意思，别机械补词。

## 检查文章、改稿和视频旁白

```bash
stop-slop detect 稿子.md
stop-slop candidates 稿子.md --out candidates.json
stop-slop compare 改前.md 改后.md --strict
stop-slop detect --shots shots.json --json
stop-slop candidates --shots shots.json
```

`candidates` 提取需要结合上下文判断的片段。`compare` 可检查标题、代码、链接和表格等结构变化。旁白文件使用 JSON 数组，例如 `[{"id":"intro","text":"今天试试新版本。"}]`，结果可按镜头定位。
