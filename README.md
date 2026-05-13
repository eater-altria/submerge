# Submerge

Clash 订阅覆写工具。启动一个 HTTP 服务，请求时自动拉取订阅、执行自定义 JS 脚本对配置进行修改，再返回处理后的 YAML。

## 工作原理

```
Clash 请求 /sub
  → 用指定 UA 拉取订阅 URL
  → 自动识别 Base64 编码并解码
  → YAML 转 JSON → 传入 JS 脚本 main(config)
  → 返回值转回 YAML → 响应给 Clash
```

## 配置文件

配置文件位于 `~/.submerge/config.yaml`：

```yaml
script: ~/.submerge/script.js      # JS 覆写脚本路径
subscription_url: "https://..."    # 机场订阅地址
user_agent: "clash-verge/v1.3.8"  # 请求订阅时使用的 UA
port: 7878                         # 监听端口，默认 7878
host: "127.0.0.1"                  # 监听地址，Docker 部署时改为 0.0.0.0
```

## JS 脚本

脚本需导出一个 `main` 函数，接收并返回 Clash 配置对象：

```js
const main = (config) => {
  if (!config.proxies) config.proxies = [];
  if (!config["proxy-groups"]) config["proxy-groups"] = [];
  if (!config.rules) config.rules = [];

  // 在这里修改 config ...

  return config;
};
```

## 本地运行

**编译：**

```bash
cargo build --release
```

**启动：**

```bash
./target/release/submerge
```

**在 Clash 中填写订阅地址：**

```
http://127.0.0.1:7878/sub
```

## Docker 部署

`~/.submerge/config.yaml` 中 `host` 必须设为 `0.0.0.0`。

**拉取并运行：**

```bash
docker run -d \
  --name submerge \
  --restart unless-stopped \
  -p 7878:7878 \
  -v ~/.submerge:/home/submerge/.submerge \
  your-dockerhub-username/submerge:latest
```

**或使用 docker compose：**

```bash
docker compose up -d
```

`docker-compose.yml` 默认挂载 `~/.submerge`，可通过环境变量覆盖：

```bash
SUBMERGE_CONFIG_DIR=/path/to/config docker compose up -d
```

**查看日志：**

```bash
docker logs -f submerge
```

## 发布多平台镜像

推荐通过 GitHub Actions 自动构建，同时支持 `linux/amd64` 和 `linux/arm64`。

在 GitHub 仓库 **Settings → Secrets → Actions** 中添加：

| Secret | 说明 |
|--------|------|
| `DOCKERHUB_USERNAME` | Docker Hub 用户名 |
| `DOCKERHUB_TOKEN` | Docker Hub Access Token |

推送到 `main` 分支或打 `v*` tag 时自动触发构建并推送镜像。也可在 Actions 页面手动触发。

本地仅构建当前架构（用于测试）：

```bash
make build IMAGE=your-dockerhub-username/submerge
```

## 目录结构

```
~/.submerge/
├── config.yaml      # 主配置
└── script.js        # JS 覆写脚本
```
