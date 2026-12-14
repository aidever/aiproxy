# 径 · Android 远程规则管理测试版

这是 Android 8.0+ 的原生 Activity 测试包，不是手机代理/VPN。它只管理你连接的 Windows、macOS 或 Linux 径服务；**手机的 VPN、系统代理和 DNS 都不会变动。** 仅申请网络连接权限。需要一个另行启动的径桌面/无头服务，以及本目录的测试网关。不托管云服务，不默认开放任何公网端口。

## 手机试用

1. 在电脑上运行 jingd，确保本机 http://127.0.0.1:18680 可打开。若服务自定义了端口，网关也传同一个 --jingd-port。**不要**将这个未经远程鉴权的 18680 端口开放到网络。
2. 让手机与电脑处在受信任的私网，决定电脑的一个具体私网 IP（例如 192.168.1.10，请换成自己的）。检查同一网络或已有私网通道是否允许手机到电脑的连接。网关只用于这个小范围测试，不放公网，不做端口转发，不用于生产。
3. 在电脑上生成访问令牌和一张匹配该 IP 的短期证书。命令需要 Python 3 和支持 req -addext 的 OpenSSL（Windows 的 Python 命令可能是 python 或 py）。运行网关不需要 Android SDK。Windows 没有 OpenSSL 时，可直接使用你已配置、匹配管理域名的可信 TLS 证书和私钥（或者在已有证书工具的受信电脑上生成测试证书）。没有你自己控制的证书和私钥就先不要开网关；安装包没有内置私钥，也不支持把 TLS 验证关掉。

        python3 gateway/jing_remote.py --generate-token jing-remote.token
        openssl req -x509 -newkey rsa:2048 -nodes -days 7 -keyout jing-remote.key -out jing-remote.crt -subj "/CN=192.168.1.10" -addext "subjectAltName=IP:192.168.1.10"
        python3 gateway/jing_remote.py --listen 192.168.1.10 --allow-private-lan --cert jing-remote.crt --key jing-remote.key --token-file jing-remote.token

   默认网关仅监听 127.0.0.1:18781；上例中的两个私网参数是从手机跨设备连接时才需要的明确授权。如果已有系统信任的证书，也可用它和匹配的证书 SAN 运行；若通过域名访问，在网关指定 --authority 域名:端口，并保证域名小写且证书匹配。确需调整防火墙时，也只放行手机所在的受信任私网和指定端口，不能直接放公网。请保护访问令牌和私钥文件（Unix 权限 0600；Windows 使用当前用户独有的目录和 ACL）。

4. 安装 Jing-Android-Remote-Test.apk（测试签名，不是 Play 商店版）。输入网关终端输出的 HTTPS 地址、令牌文件中的单行令牌。自签测试证书还要粘贴同一终端显示的 SHA-256 指纹并核对。**不粘贴指纹时使用系统信任链；写入指纹也仍验证目标主机名与有效期。** 不支持明文 HTTP 或重定向。
5. 写「让 example.com 走 REJECT」→「生成预览」→ 查看待生效规则 → 确认应用。只有真实远端回执后才显示已生效；有需要可点「撤销上次」。手机上未接管流量，远端既有连接也不承诺迁移。测试完停止网关；应用不保存令牌到本地文件。令牌支持轮换：生成新文件并原子换到原来的路径，旧令牌下次请求即失效；不要复制到聊天或日志。

## 构建测试 APK

Linux 安装 Android platform 35、build-tools 35.0.0、Java 21、ECJ 3.40.0；本客户端不需要 Gradle、NDK 或 WebView。用私有测试密钥（这个口令只是给测试证书工具的示例，**勿用于正式发布**）：

    keytool -genkeypair -keystore /your/private/jing-test.jks -storepass android -keypass android -alias jingtest -keyalg RSA -keysize 2048 -validity 3650 -dname "CN=Jing Android Test"
    export JING_ANDROID_TEST_KEYSTORE=/your/private/jing-test.jks
    export ANDROID_BUILD_TOOLS=/your/sdk/build-tools/35.0.0
    export ANDROID_PLATFORM_JAR=/your/sdk/platforms/android-35/android.jar
    export ECJ_JAR=/your/path/ecj-3.40.0.jar
    bash build-test-apk.sh

离线基线 3a2dc71 的径可用于网关。网络回归命令：

    python3 tests/remote_smoke.py /path/to/jingd /path/to/mihomo /path/to/ecj.jar

回归只建回环测试连接，使用 Android 相同 Java TLS 客户端，验证真实径和 Mihomo 的路由变化，不要求云 API。APK 格式、签名和管理通路的测试不等于在 Android 手机安装实测，更不是 VpnService 验收。APK 签名密钥、令牌和私钥都不包含在源码包内。
