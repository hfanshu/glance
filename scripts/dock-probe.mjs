// One-shot CDP probe: prints the dock's real DOM geometry as JSON.
// Usage: node scripts/dock-probe.mjs [ws-url]
const wsUrl = process.argv[2];
if (!wsUrl) {
  console.error("usage: node dock-probe.mjs <websocket-url>");
  process.exit(1);
}

const expression = `(() => {
  const rect = (el) => {
    if (!el) return null;
    const r = el.getBoundingClientRect();
    return { x: Math.round(r.x), w: Math.round(r.width), h: Math.round(r.height) };
  };
  const items = [...document.querySelectorAll('.dock-item')].map((el, i) => ({
    i,
    w: Math.round(el.getBoundingClientRect().width),
    left: Math.round(el.getBoundingClientRect().left),
    name: el.getAttribute("title") ?? "",
  }));
  const icon = document.querySelector('.dock-icon');
  return JSON.stringify({
    innerWidth: window.innerWidth,
    innerHeight: window.innerHeight,
    dpr: window.devicePixelRatio,
    bar: rect(document.querySelector('.dock-bar')),
    iconStyle: icon ? { w: Math.round(icon.getBoundingClientRect().width) } : null,
    count: items.length,
    items,
  });
})()`;

const ws = new WebSocket(wsUrl);
const timer = setTimeout(() => {
  console.error("timeout");
  process.exit(2);
}, 8000);

ws.addEventListener("open", () => {
  ws.send(JSON.stringify({ id: 1, method: "Runtime.evaluate", params: { expression, returnByValue: true } }));
});

ws.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  if (message.id === 1) {
    clearTimeout(timer);
    const value = message.result?.result?.value;
    if (value) {
      const data = JSON.parse(value);
      console.log(`innerWidth=${data.innerWidth} dpr=${data.dpr} bar=${JSON.stringify(data.bar)} count=${data.count}`);
      console.log("items:", data.items.map((it) => `${it.i}:${it.name}`).join(" | "));
    } else {
      console.log("no value:", JSON.stringify(message).slice(0, 400));
    }
    ws.close();
    process.exit(0);
  }
});

ws.addEventListener("error", (event) => {
  console.error("ws error", event.message ?? "");
  process.exit(3);
});
