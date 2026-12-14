# 径 Android VPN 测试版
独立 Android 原生测试版，运行实际 Android VPN，不是远程管理端。安装后不会自动连接。点「启动 VPN」并通过 Android 授权后，默认 IPv4/IPv6 路由接入 Mihomo gVisor 数据面，TCP/UDP 转发能力取决于所配节点和真实测试结果。点「停止 VPN」或撤销授权后释放隧道，未启用系统始终在线或网络封锁。

内置规则为 MATCH,DIRECT，Mihomo 处理路由后直出，不隐藏公网 IP。内置常规 DNS 上游是 1.1.1.1、9.9.9.9；不声称 DNS 隐私或无泄漏。Android 私人 DNS、加密 DNS、实际 IPv6 出口和节点协议需分别验收。

切换到节点：停止后从系统文件选择器导入你信任的本地 YAML；该文件只存于应用私有目录，不上传。应用只读取有限顶层字段（proxies、proxy-groups、rules、sub-rules、hosts，以及部分 dns 字段）。控制器、监听端口、文件提供器、任意绑定网卡等不能通过导入开启。不会获取订阅 URL，不支持被省略能力的配置。配置请自行保管；这是可调试的签名测试版，不应导入生产凭据。无任何帐号登录、遥测或第三方管理服务。

## 构建
Java 17+、Go 1.25.5、Android SDK 平台 35、SDK build-tools 35.0.0、NDK r28c。通过 `ANDROID_SDK_ROOT` 和 `ANDROID_NDK_HOME` 设置路径。本地运行 `./build.sh arm64-v8a`；x86_64 模拟器用 `./build.sh x86_64`。脚本生成本地测试证书，不将私钥包含进 APK 或源码包。APK 默认可调试（方便自有测试）；不是生产版。

## 源与许可
GPL-3.0；`native/go.mod` / `go.sum` 固定连接 Mihomo v1.19.17（a001b1b11008ba469442e5e59b058dd032263470），可从 https://github.com/MetaCubeX/mihomo/tree/v1.19.17 获取相应引擎源码；Android TUN FD 接入思路参考 https://github.com/MetaCubeX/ClashMetaForAndroid/tree/7d82b6ca8f35d16db7b19dcf5d6aded4e5f89088/core/src/main/golang/native 。本目录含应用、JNI 和构建脚本。
