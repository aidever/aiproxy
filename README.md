# 径 · AI Proxy

让代理规则像说话一样容易改。不先学 YAML：描述意图 → 看规则差异 → 确认应用 → 随时撤销上次应用。

当前交付是第一个可运行切片：无头 Linux 的 Rust 服务和同源 Web 工作台，连接真实 Mihomo。它提供本机 HTTP/SOCKS 代理，不改系统代理、DNS 或 VPN。Windows/macOS 壳、Android VPN 和 OpenAI OAuth 尚未交付，不能当作四端安装包使用。

## 跑起来

需要支持 Rust 2024 的近期 stable 工具链，和一个适合架构的 Mihomo 二进制。当前集成测试使用 [Mihomo 1.19.34](https://github.com/MetaCubeX/mihomo/releases/tag/v1.19.34)。

```sh
cargo build --locked -p jingd
./target/debug/jingd /absolute/path/to/mihomo examples/base.yaml .jing
```

打开 [http://127.0.0.1:18680](http://127.0.0.1:18680)。可以写「让 example.com 走 REJECT」，先看差异，再应用。把测试客户端的 HTTP 或 SOCKS 代理设为 `127.0.0.1:18682`，新连接使用规则；未使用这个代理的应用不会被接管。Web 和内核控制接口只监听 IPv4 回环地址；不要转发给不受信任的用户。远程自用可通过 SSH 转发工作台端口，并在本机保持相同端口。

未启用模型时，工作台支持固定句式「让 example.com 走 DIRECT」，或「让域名及子域名 example.com 走 DIRECT」。启用 Responses 兼容接口后，可以用自然语言描述单条规则。在可信运行环境中设置 `JING_MODEL`、`JING_MODEL_API_KEY`，可选 `JING_MODEL_BASE_URL`（不含末尾 `/responses`；默认 OpenAI API）。模型会收到你的原话和配置中的策略组**显示名**；不要在两者里填秘密。不会发送原始配置、订阅、节点地址或代理凭证。接口应支持 SSE 和 JSON Schema 输出。本版本只支持 API key，不把 ChatGPT 订阅当作 API key。

在 Unix 上，使用权限为 0700 的私有状态目录，Mihomo 控制凭证每次启动重新生成。服务读取你自己信任的本地 Clash YAML；不粘贴第三方脚本或未审查的配置。启动后以状态目录中的已提交版本为准，不会用更改后的基础 YAML 覆盖现有规则。

## 验证

```sh
cargo test --locked --workspace
cargo build --locked -p jingd
env -u DISPLAY -u WAYLAND_DISPLAY python3 tests/headless.py target/debug/jingd /absolute/path/to/mihomo
```

工作台浏览器回归：在独立的临时状态目录启动服务，安装 `puppeteer-core`，用 `CHROME` 指定 Chromium，再运行 `node tests/workbench.mjs http://127.0.0.1:18680`。测试会在该临时实例实际应用、撤销规则，不要对日常实例运行。

[实现边界与四平台路线](docs/architecture.md) · [上游来源](vendor/UPSTREAM.md)
