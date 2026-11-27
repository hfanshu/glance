// Captures a CDP page to a PNG file via Page.captureScreenshot.
// Usage: node scripts/cdp-shot.mjs <ws-url> <out.png>
import { writeFileSync } from "node:fs";

const [wsUrl, outPath] = process.argv.slice(2);
if (!wsUrl || !outPath) {
  console.error("usage: node cdp-shot.mjs <ws-url> <out.png>");
  process.exit(1);
}

const ws = new WebSocket(wsUrl);
let nextId = 1;
const pending = new Map();

function call(method, params = {}) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params }));
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
}

ws.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  const entry = pending.get(message.id);
  if (!entry) return;
  pending.delete(message.id);
  entry.resolve(message.result ?? {});
});

ws.addEventListener("error", () => {
  console.error("ws error");
  process.exit(3);
});

ws.addEventListener("open", async () => {
  try {
    const result = await call("Page.captureScreenshot", { format: "png", fromSurface: true });
    if (!result.data) {
      console.error("no data:", JSON.stringify(result).slice(0, 200));
      process.exit(4);
    }
    writeFileSync(outPath, Buffer.from(result.data, "base64"));
    console.log(`saved ${outPath}`);
    ws.close();
    process.exit(0);
  } catch (error) {
    console.error("failed:", error.message);
    process.exit(5);
  }
});
