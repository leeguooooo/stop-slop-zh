# stop-slop-zh

让助手写中文时少说套话，保留你真正要说的事。可以用来回消息、改文章、写技术文档，也能学你平时的口吻。

| 对方说 | 你可以怎么回 |
| --- | --- |
| “周末的也一起导出来。” 你刚问过要不要算周末 | 继续做，不用再回一句“收到，弄完通知你” |
| “表导出来了吗？” 你还没有权限 | “我没导出权限，能帮我开下吗？” |
| “上线前说一声，我要停同步。” | “好，上线前我告诉你” |

[安装与更新](#安装与更新) · [学习我的写法](#让助手学你怎么回消息) · [接入 Shikigami](#接入-shikigami) · [命令行参考](references/cli.md) · [更新记录](CHANGELOG.md)

## 安装与更新

在项目目录安装写作技能，按提示选 Claude Code、Codex 或其他支持技能的客户端。

```bash
npx skills add leeguooooo/stop-slop-zh
```

多个项目共用时，在命令末尾加 `-g`。更新时在原安装位置运行 `npx skills update stop-slop-zh`。全局和项目可能各有一份，升级后可让助手报出实际读取的 `SKILL.md` 路径。

**写中文只装技能就够了。** 试着把下面这段发给助手。

> 用 stop-slop-zh 帮我回同事，只给正文。他问“谁来导入？我要申请权限吗？”我负责导入，他不用申请。

期望回复是“我来导入，你不用申请”。如果助手没自动使用技能，可以在请求中点名。

<details>
<summary>手动安装、Projects 和 API 用法</summary>

- 手动安装时，把 [SKILL.md](SKILL.md)、[references/](references/) 和 [scripts/](scripts/) 放在客户端的同一个技能目录下，保留相对路径。
- 在 Claude Projects 或 ChatGPT Projects 里，上传技能和所需参考文件，明确要求助手按这些文件改稿。没有本机文件权限时，可以把个人偏好直接贴进对话。
- 用 API 时，把技能和相关参考内容放入系统指令，待改原文单独作为用户输入。可加一句「保留数字、限定条件、时态和归因，只输出改好的正文」。
- 人工校稿可以直接看 [SKILL.md](SKILL.md) 第六节的交付前清单。

</details>

## 起草时先看上文

对方先问“你刚发过测试版吗”，又问“怎么还是旧版”。只答“发过”会漏掉第二个问题。原因还没查清，可以说“我下午发过，怎么还是旧版我查下”。

如果上一条说“开始导入了”，后来发现权限没开，一行也没写进去，就要更正：“还没导进去，我没有写入权限。”对方只说了“好”，也不能让误解留着。

同一件事，收件人不同，需要知道的也不同。

| 场景 | 写法 |
| --- | --- |
| 同事问报表交了没 | 交了，附件还在补 |
| 给等着验收的人汇报 | 报表已交，附件补齐前还不能验收 |
| 群里已经有人说“我来补附件” | 没有新信息就停。若只有你知道截止时间，补一句“四点前要交” |

改短之前先核对事实。“换份新的，加密后发你”不能缩成“加密后发你”，否则对方不知道你还会换新。风险、时限、承诺和没验证的部分，只要影响下一步就要留下。

## 让助手学你怎么回消息

可以只说偏好，不必上传聊天记录。

> 我一般先说结果，熟人私聊不叫名字。沿用我已有的写作偏好，先试写一条，不保存。

也可以提供三五组脱敏对话，标明哪些是你亲手写的。对方的话只用来理解上下文。助手代写的版本可以当反例，不会自动当作你的习惯。

```text
对方：文件放哪了？
我：群里置顶了

对方：我先去开会，晚点再看
我：（没有回复）
```

让助手换个场景试写。改回你会说的话，再说明原因。例如“我删掉开头，因为刚说过。换个群得保留”。检验效果时，先看该不该回、有没有漏掉事实，再看第一稿能不能直接用。详见[口吻学习](references/chat-style.md)、[盲测](references/chat-style.md#怎么做盲测)和[增量学习](references/incremental.md)。

也可以[从指定的飞书对话取样](references/incremental.md#从-shikigami-取样本)。

### 偏好存在哪

安装不会自动建档。已有个人模式时，助手只复用写作偏好，不继承操作权限。没有个人模式也可以直接写。你同意保存后，有文件权限的助手才会写入本机。

| 本机文件 | 用途 |
| --- | --- |
| `~/.config/stop-slop-zh/personal-mode.md` | 跨场景的基础写法。已有个人技能时直接引用，不重复生成 |
| `~/.config/stop-slop-zh/chat-style.md` | 聊天时的具体习惯，保留旧版偏好 |
| `~/.config/stop-slop-zh/learning/` | 选择保存后才有的匿名学习进度 |

可以要求查看、调整或删除偏好，见[个人模式](references/personal-mode.md)。个人文件不随技能发布。贴进云端助手的内容仍会由对应服务处理，请先去掉姓名、账号、凭证和内部链接。

## 改文章和技术文档

| 原稿 | 改稿 | 保留了什么 |
| --- | --- | --- |
| 我们计划在下周进行灰度发布工作。 | 我们计划下周灰度发布。 | 时间和计划状态，没写成已发布 |
| 当请求发生超时的情况下，应当使用原请求编号进行重试。 | 请求超时后，用原请求编号重试。 | 触发条件和重试约束 |
| 我来查下，晚点回你 | 我来查下，晚点回你 | 本人已经接手，也答应了回复，原话可以不动 |

写变更说明时，先讲读者要改哪一处，再把兼容条件和失败处理放到对应步骤旁。私聊可以接着上文说，文档要让第一次从链接点进来的人也能照着做。

更多例子见 [改写对照](references/examples.md)。校稿时可以按需查 [词语](references/phrases.md)、[句式](references/structures.md)、[标点](references/punctuation.md) 和 [语义](references/semantic.md)。涉及合同、论文、公文等有固定规范的文本，优先保留准确含义和文体要求。

## 接入 Shikigami

使用 [Shikigami](https://github.com/leeguooooo/shikigami) 代写飞书消息时，请分别更新 Shikigami 和本地检测器。自动写前提示需要 Shikigami v0.74.0 和 stop-slop v1.28.0 或更高版本。

```bash
curl -fsSL https://raw.githubusercontent.com/leeguooooo/stop-slop-zh/main/install.sh | sh
stop-slop --version
shikigami --version
```

已经安装 Shikigami 可以用 `shikigami upgrade` 升级。检测器提供两种 macOS 安装包，其他平台见[源码安装](references/cli.md#安装和升级)。单独更新技能不会更新这两个命令。

| 入口 | 什么时候检查 |
| --- | --- |
| 飞书中文私聊唤醒、群聊唤醒、自动起草 | 模型动笔前，Shikigami 把当前可见的近期对话交给本机 `brief`，提示该答什么、是否可以不回 |
| 简短应声后继续办事 | 在本机给下一稿提示，不把提示发进聊天 |
| 已经写好正文的 `lark send` 或 `lark reply` | 只能检查已有文字。想先看建议时，使用下面的本地预检 |
| 自己接入模型 | 先调用 `brief`，再把提示和原问题交给模型。用 `detect` 检查成稿 |

```bash
shikigami lark send --check -- --text "文档看了，没问题，和我们定的一致。"
```

这条命令不会发消息。写前提示依赖当前可见的对话，缺少历史时可能判断不准。提示不会自动取消任务、替你答应事情或改变发送权限。

## 命令行检测器

```bash
# 写前，输入对方的问题
printf '%s' '能帮我导出这周的数据吗？' | stop-slop brief -

# 写后，检查本地文件
stop-slop detect reply.txt --chat
stop-slop detect article.md
```

[命令行参考](references/cli.md) 包含对话 JSON 示例、改稿保真检查、Claude Code 钩子、视频旁白和版本对比。检测器不会改写文件。命中只能作为复核线索，不能判断作者身份。

## 如何理解检测结果

在 [HC3-Chinese 历史测试](tests/hc3/README.md) 中，v1.17.0 检测了至少 200 个汉字的回答。真人回答有 76.2% 至少一项超线，GPT-3.5 回答为 73.2%。不能据此判定作者身份，这组数字也没有衡量新版私聊规则的效果。

规则旁的证据标签区分外部统计、本项目观察和可读性建议。改稿有没有丢掉事实或改错语气，另看[保真回归用例](tests/README.md)。原稿缺数据时，别为了提高评分补造数字或亲身经历。

<details>
<summary>相关项目和学习方法</summary>

如果想自己设计口吻学习或测试流程，可以参考下面几个项目。它们都不是运行本技能的依赖。

- [write-like-me](https://github.com/conorbronsdon/write-like-me) 会留出样本检查风格是否一致。样本很少时，把观察到的习惯当作待确认的猜测。
- [Talking](https://github.com/tezz-e/talking) 根据对话关系和用户修改过的草稿调整回复。手动试用时，可以只比较熟人私聊和工作群的写法，不用上传整份记录。
- [writing-style-skill](https://github.com/lovstudio/writing-style-skill) 写作前先整理可核实的事实。改技术稿时，可以先列出不能改动的数字、版本和判断依据，写完逐项核对。

</details>

## 反馈和参考

遇到误报或漏报，欢迎用[反馈表单](https://github.com/leeguooooo/stop-slop-zh/issues/new?template=new-pattern.yml)提交脱敏例子。请说明场景、原句和你希望保留或修改的地方。新套话至少在三篇不同来源的 AI 输出中出现，才考虑加入词表。

- [hardikpandya/stop-slop](https://github.com/hardikpandya/stop-slop) 提供了词汇、句式和评分的设计思路。
- [larashero3-dotcom/lieflat-less-ai-tone](https://github.com/larashero3-dotcom/lieflat-less-ai-tone) 的公开结论用于规则 11–14、改写纪律、慎改清单和语义判据。原项目以 CC BY-NC 4.0 发布，原始语料未公开，本项目无法独立复核其统计结果。规则说明重新撰写，Rust 检测器独立实现。

[MIT 许可证](LICENSE)
