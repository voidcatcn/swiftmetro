# SwiftMetro

SwiftMetro 是一款开源 2D 地铁建造与城市模拟游戏：玩家在可复现的地球化地形上选址建镇、探测地下岩层、自由铺设带真实几何与道岔的轨道，并在符合地质规律的隧道、高架与地面方案之间取舍。城市由地铁可达性驱动生长。

当前仓库已完成四个阶段的核心玩法闭环：

- Rust 确定性模拟内核：地形、水系、地表材质、四层岩体柱、隧道与桥墩地基判定；
- 区域地质探测：永久揭示、部分重叠按新网格计费、地表/地质双视图；
- 初始聚落候选评分、初始城市与由地铁站点可达性驱动的每日生长；
- 车站工程：地面/高架/地下站、常用站台模板、独立线路接入名额、站台 4/6/8 节与征地补偿；
- 自由轨道：点击节点延伸平滑三次贝塞尔曲线、节点方向、道岔几何、自动/地面/高架/隧道选择；
- 轨道控制：单向轨、道岔优先级与基于物理轨道图的最短可行路径；
- 运营网络：有序站点与可选经由节点、环线/折返、自动闭塞、真实列车与容量；
- 车辆编组：`8A / 6A / 4A / 8B / 6B / 4B`，站台长度与线路接入名额分别校验；
- 客流：连续步行成本、站点选择、换乘、候车、拥堵、票款与目标统计；
- 换乘：按线路实际分配的股道与月台模板计算同台、异台和上下层换乘时间；
- 本地多存档、15 秒自动保存、IndexedDB 二进制存档、版本检查与种子配置分享；
- PWA 清单与生产环境离线缓存；
- 固定步长时间推进与 `暂停 / 1× / 2× / 4× / 8×`；
- WebAssembly + TypeScript + PixiJS 浏览器界面；
- Rust 单元测试与 Playwright 浏览器交互测试。

完整产品约束见 [`docs/DESIGN.md`](docs/DESIGN.md)。

## 架构

```text
crates/swiftmetro-core   纯 Rust 模拟内核，不依赖渲染或浏览器
crates/swiftmetro-wasm   wasm-bindgen 适配层
web                      TypeScript + Vite + PixiJS 前端
data/game.rules.json     版本化基础规则数据
docs/DESIGN.md           已确认的设计基线
```

所有地形生成、探测、地质判定与后续的轨道、客流、城市和运营规则都必须留在 Rust 内核中。前端只负责输入、表现与界面状态。

## 开发环境

需要：

- Rust stable，以及 `wasm32-unknown-unknown` target；
- Node.js 22+ 与 npm；
- 与 `Cargo.lock` 中 `wasm-bindgen` 同版本的 CLI。

为避免全局安装，浮浮酱推荐将 `wasm-bindgen` 安装到工作区忽略目录：

```powershell
cargo install wasm-bindgen-cli --version 0.2.132 --locked --root target/tools
```

如果系统中的 `wasm-bindgen` 版本匹配，也可直接使用。`wasm-bindgen-cli` 版本应与 `Cargo.lock` 里的 `wasm-bindgen` 保持完全一致。

## 运行

```powershell
Set-Location "web"
npm install
npm run dev
```

开发服务器默认运行在 `http://127.0.0.1:5173`。

## 验证

```powershell
cargo test --workspace
Set-Location "web"
npm run build
npm run test:e2e
```

端到端测试默认使用本机 Microsoft Edge（`channel: "msedge"`）。没有 Edge 的环境可修改 `web/playwright.config.ts`，改用已安装的 Chromium 或运行 `npx playwright install chromium`。

## 当前操作

1. 在“创建新城市”中选择种子、地图尺寸、资金模式和目标；
2. 在地图候选标记或右侧列表中选择初始聚落；
3. 选择“探测”工具，调整半径并点击地图揭示地下区域；
4. 选择“车站”工具配置站体、站台模板、线路接入名额和站台长度，然后点击地图建设；
5. 选择“轨道”工具，点击已有车站/自由节点作为起点，移动鼠标预览并点击空地或节点完成曲线连接；必要时调整节点方向和结构形式；
6. 选择“线路”工具：新建线路，在地图上依次点击车站或经由节点；系统自动在物理轨道图上补全路径；
7. 为线路选择 `8A / 6A / 4A / 8B / 6B / 4B` 编组与列车数量，购置列车后启动时间即可看到列车、乘客与拥堵；
8. 在“查看”工具中点击某段轨道，可设置运行方向与道岔优先级；点击站点可查看地下剖面与工程属性；
9. 使用“存档”管理本地多存档，或复制种子配置分享给他人；
10. 使用“平移”工具、中键拖动或鼠标滚轮移动与缩放地图。

## 许可

MPL-2.0，见 [`LICENSE`](LICENSE)。
