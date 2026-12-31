# GitHub 自动同步到 Gitee

GitHub `Wcof/pm-agent` 是主仓库，Gitee https://gitee.com/wcof/pm-agent 是同步仓库。

## 同步行为

`.github/workflows/sync-gitee.yml` 在 GitHub `main` 收到推送时启动，也支持在 GitHub Actions 中手动运行。每次取当前最新 `main`，通过 SSH 普通推送到 Gitee `main`，再读取远端提交号核对。任务串行执行，最长运行 10 分钟。

仅同步 `main`，不自动同步其他分支、标签、Release、Issue 或 PR。工作流独立于现有工程 CI，GitHub 收到提交即触发。不要直接修改 Gitee `main`；如果出现分叉，普通推送会失败，保留 Gitee 独有提交，由维护者核对后处理。

## 凭据与启用

使用单独生成的自动化 SSH 密钥。公钥添加到 Gitee 的个人 SSH 公钥，私钥只保存为 GitHub `Wcof/pm-agent` 仓库级 Actions Secret：`GITEE_SYNC_SSH_KEY`。不复用本机日常私钥，不将私钥提交到 Git，不在日志输出私钥。

Gitee 当前部署公钥页面明确要求写操作使用个人公钥，因此该同步密钥具有 Gitee 账号权限，无法通过部署公钥限制为仅写本仓库。需要更严格隔离时，应使用仅被授予目标仓库权限的专用账号。

SSH 主机公钥固定为本机已有可信连接使用的 Gitee ED25519 公钥，开启严格主机校验。Gitee 轮换主机密钥时，必须核实新公钥后再更新，不能关闭校验。

工作流提交到 GitHub `main`、Secret 配置完成、公钥授权完成后才能运行。实际启用和验证状态以 `ROADMAP.md` 为准。

## 验证与停用

在 GitHub Actions 查看 `Sync main to Gitee`，确认运行成功以及日志中的远端提交号。可在本机执行：

```sh
rtk git ls-remote origin refs/heads/main
rtk git ls-remote gitee refs/heads/main
```

停用时在 GitHub Actions 禁用该工作流。撤销凭据时删除对应 GitHub Secret 和 Gitee 自动化公钥，保留本机日常公钥与其他配置。

GitHub Secret 使用官方加密存储与注入机制，见 https://docs.github.com/en/actions/how-tos/write-workflows/choose-what-workflows-do/use-secrets 。
