# Stop AI Slop · 中文版

让 AI 写出来的中文不再像 AI 写的。

这是一套提示词 Skill，给 Claude / GPT / Gemini / 文心 / 通义 / DeepSeek 等模型用，识别并消除中文 AI 写作的典型痕迹：套话、排比三件套、名词化动词、抽象主语、金句收尾、总分总八股。

灵感来自 [hardikpandya/stop-slop](https://github.com/hardikpandya/stop-slop) 英文项目。中文 AI 味跟英文的指纹完全不一样，规则、词表、句式和评分都是为中文重新做的，没有照着英文翻。

---

## 这套规则解决什么

你大概见过这样的中文：

> 在当今 AI 蓬勃发展的时代，我们正面临前所未有的机遇与挑战。AI 不仅是一种工具，更是一种思维方式，是推动社会进步的重要力量。让我们以更开放的姿态拥抱变化，共创美好未来。

每一句都对，但你一眼能看出是 AI 写的。本 Skill 要解决的就是这种"每一句都对、但合在一起就是 AI"的问题。

给同事发消息时，先看上一句。对方问“谁来迁库？我要申请权限吗？”，直接回“我来迁，你不用申请”。代写时用发件人自己的口吻，别把他写成托人带话的第三方。写技术变更时，让开发看完第一屏就知道要改哪里，兼容条件和重试分支放在对应操作旁。

## 项目结构

```
.
├── SKILL.md              核心：14 条改写规则 + 技术文档 / 回复专项 + 改写纪律 + 慎改清单 + 5 维评分（自查用）
├── README.md             本文件
├── CHANGELOG.md          套话黑名单的更新记录
├── install.sh            stop-slop 检测器一行安装脚本
├── tests/                改稿保真回归用例（不检测 AI 味，查有没有改坏原意）
├── cli/                  stop-slop 检测器源码（Rust）
└── references/
    ├── chat-style.md     首次试写、个人口吻学习和偏好管理
    ├── phrases.md        18 类禁用词汇黑名单（含英译洋腔 / 无名归因 / 评级悬念词 / 回复类客套）
    ├── structures.md     26 类句式套路（含三件套 / 抽象主语 / 标题套路 / 评级悬念开头 / 转述腔 / 翻译腔 / 衔接连环等）
    ├── punctuation.md    标点指纹（破折号 / 分号 / 省略号 / 感叹号 / 双引号 / 括号）
    ├── semantic.md       语义层判据（同义重命名 / 衔接连环 / 冒号分类 / 高度同构三连）
    └── examples.md       8 个场景的 Before/After 改写示例（含技术方案 / 复盘 / 对外通知 / 回提问）
```

## 怎么用

### 方式 1：一行安装（推荐）

支持 [skills CLI](https://www.skills.sh) 的客户端（Claude Code 等），一行装好：

```bash
npx skills add leeguooooo/stop-slop-zh
```

装到全局：

```bash
npx skills add leeguooooo/stop-slop-zh -g
```

安装后，写中文 / 改稿 / 审稿时 Claude 会按 description 自动触发本 Skill；SKILL.md 和 `references/` 一并装好，无需手动 `cd`。

#### 让它学你平时怎么回消息

安装后可以直接说“学一下我平时怎么回消息”。第一次请它代写聊天时，它也会在草稿外邀请你提供几组脱敏对话。可以跳过，也可以只说偏好。比如：

> 对方：文件放哪了？
>
> 我：群里置顶了
>
> 对方：今天能发吗？
>
> 我：先等等 还有一项没测

它也会看你什么时候只回一句、什么时候会先问清楚再给方案。比如同事说“改到周五了，我来更新邀请”，你同意的话回个“好”就够了。需要完整交接时，仍会写清分工和限制。

它会分场景试写，你可以直接把不顺口的地方改给它看。聊天原文不用放进项目。默认只在当前对话里使用，经过你确认，有文件权限的助手可以把简短偏好存到个人目录 `~/.config/stop-slop-zh/chat-style.md`。随时可以说“查看我的聊天偏好”“以后不要问”或“忘掉聊天偏好”。

[完整学习流程](references/chat-style.md) 由使用技能的助手执行。安装命令和命令行检测器都不会去读聊天记录。

### 方式 2：手动放进 skills 目录

把整个目录放到 Claude Code 能扫到的 skills 路径下，或直接 `cd` 到本目录后，第一句对话告诉 Claude：

> 请按 SKILL.md 的规则改写下面这段中文。

Claude 会自动读取 SKILL.md 和 references。

### 方式 3：Claude Projects / ChatGPT Projects

把 `SKILL.md` 和 `references/*.md` 全部上传到 Project 的知识库。然后在系统提示或第一句对话里写：

> 你扮演中文 AI 味消除助手。所有改写任务都要遵循 SKILL.md 的规则和改写纪律。模糊时优先查 references/phrases.md 和 references/structures.md。

### 方式 4：单次 API 调用 / Cherry Studio / 其他客户端

把 `SKILL.md` 全文塞进系统提示。`references/*.md` 可以按需放入，或拼成一个长 prompt。

最小可用 prompt 模板：

```
你的任务是消除中文 AI 写作痕迹。严格按以下规则操作：

[此处粘贴 SKILL.md 全文]

改稿时意思不变优先于去 AI 味：数字、限定、时态、归因和作者判断都要保留，
原文没有的事实不要补。只输出改好的终稿。

用户输入：[待改写文本]
```

### 检测器（可选）

用 `stop-slop detect message.txt --chat --json` 单独检查私聊。每个文件放一条消息。IM1 提醒检查开头的点名报幕，例如“几条都定了”后面又逐条复述。普通文档不启用这条规则。检测器只看输入文本，不读取聊天记录或个人偏好。代写助手需要在实际发送前重读个人偏好并对照上文。

`stop-slop` 是配套的命令行检测器，只检测不改写，按 SKILL.md 的规则编号输出分级报告。单文件二进制，从 GitHub Release 下载：

```bash
curl -fsSL https://raw.githubusercontent.com/leeguooooo/stop-slop-zh/main/install.sh | sh

stop-slop detect 稿子.md
stop-slop candidates 稿子.md --out c.json   # 语义层候选，配合 references/semantic.md
stop-slop compare 改前.md 改后.md --strict   # 另查 YAML / 代码 / 标题 / 链接 / 表格有没有被改动
stop-slop detect --shots shots.json --json  # 视频旁白 / 口播：[{"id":"hook","text":"…"}]，命中带镜头 id
stop-slop candidates --shots shots.json     # 口播语义层候选，每条带 shot，段间接口另带 prev_shot
```

检测器报的是"值得看一眼的地方"，不是"这篇是 AI 写的"：在 HC3-Chinese 的真人回答上，82.4% 的篇目至少有一项超线（[tests/hc3](tests/hc3/README.md)）。

默认装到 `~/.local/bin`，可用 `STOP_SLOP_INSTALL_DIR` 改目录、`STOP_SLOP_VERSION=v1.0.0` 指定版本。Windows 到 [Releases](https://github.com/leeguooooo/stop-slop-zh/releases) 下载 zip。也可以从源码装：`cargo install --path cli`。

### 方式 5：作为人工校稿清单

不接 LLM 也能用。`SKILL.md` 第六节"交付前清单"是逐条人工查的项目，写完文章对着清单走一遍。

## 用法建议

- **不要边写边查**。先把想说的写完，再用本 Skill 改写。边写边查会丢失思路。
- **从 phrases.md 第 1 / 5 / 7 / 10 类开始**：这四类（开场套话 / 程度副词 / 鸡汤收尾 / 价值判断饱和）命中率最高，最快见效。
- **三件套排比看信息，不看数量**。全文搜「，是」「，更是」「既要」「不仅」，三项说的是同一个意思才拆，三项各有信息的排比是正常中文。
- **五维评分是自查用的，不是门槛**。分数低在"实"这一维、而原文确实没有细节时，别为了凑分去补数字。要比较几个版本时再让模型打分。
- **作者的具体经历是最强武器**。AI 写不出来的不是技巧，是你知道而 AI 不知道的细节。
- **去具体 ≠ 编具体**。让模型"把抽象换成数字 / 场景"时，务必同时约束它**不许编**——没有真实细节就退回平实陈述，自己起草的稿子可以留 `[作者补充]`。否则你会得到一篇没有套话、但数据全是假的稿子，这比 AI 味更糟。
- **想批量上量，先喂文风**。把自己过去 20–30 篇文章丢给模型，让它提炼成一份"文风 JSON"（常用句长、口头禅、忌用词、人称习惯），之后每次连同待改文本一起给模型，让它照着你的底色改，而不是照 AI 的默认底色改。一次提炼，长期复用。

## 边界与坦诚

这套规则不是万能的：

- **公文 / 党政文稿**：里面的"总分总"和价值判断是规范，不是 AI 味。本 Skill 在这类文本上要保守使用。
- **法律 / 合同**：精确性优先，名词化和长定语是必要的。
- **学术论文**：被动语态和抽象主语在学术写作里是常态，不必强拆。
- **小红书 / 抖音文案**：本身就是高度套路化的格式，本 Skill 的目标变成"换一种套路"而不是去套路化。

详见 SKILL.md 第十节"什么时候不该用本 Skill"。

## 持续更新

中文 AI 文本的指纹在变。模型更新一轮，套话就换一批。

新词收录标准：在三篇不同来源（不同模型 / 不同 prompt / 不同作者）的 AI 输出里都出现过，才进黑名单。避免误伤个人风格。

欢迎用 [新套话表单](https://github.com/leeguooooo/stop-slop-zh/issues/new?template=new-pattern.yml) 反馈遇到的新型 AI 套话，特别是：
- 某个模型 / 某个版本的特有指纹
- 某个垂直领域（医美、母婴、金融）的套话
- 你试过本 Skill 但发现没盖到的场景

## 证据与注意

规则的证据强弱不一样，读之前先知道哪些有数据、哪些是经验：

- SKILL.md 每条规则后面的【】是外部实测给的证据强度，【可读性】那几条实测人机差异不显著，只为好读才改
- `references/` 三份清单每类末尾标了证据强度、检测器编号和改完怎么算过，没有外部数据的写明"本项目观察"
- SKILL.md 第八节慎改清单列的是常被当成 AI 味、实测人类用得一样多的写法
- 检测器在真人回答上也常超线（[tests/hc3](tests/hc3/README.md)），命中只说明值得看一眼，不能拿来判定一篇稿子是 AI 写的

外部实测的数字来自 lieflat-less-ai-tone 公开的结论，它的语料没有公开，我们没法独立复核。

## 致谢

- [larashero3-dotcom/lieflat-less-ai-tone](https://github.com/larashero3-dotcom/lieflat-less-ai-tone)：中文 AI 写作特征的两轮实测（629 篇对照 + 270 对同题配对）。本项目的证据标签、规则 11–14、改写纪律、慎改清单和语义层判据都参考了它公开的研究结论。该项目以 CC BY-NC 4.0 发布，本项目没有复制它的文本和代码：规则说明是重写的，`stop-slop` 检测器是独立的 Rust 实现，只引用了它公开的统计数字

- [hardikpandya/stop-slop](https://github.com/hardikpandya/stop-slop)：英文版项目，提供了三层架构（词汇黑名单 / 句式模式 / 评分量规）的设计思路
- Anthropic Skill 规范：本项目按 Claude Skill 标准组织文件结构

## 协议

MIT
