// Drags a dock icon with real CDP input events and reports the resulting order.
// Usage: node scripts/dock-drag-test.mjs <ws-url> <from-index> <to-x-offset-items>
const [wsUrl, fromArg, deltaArg] = process.argv.slice(2);
if (!wsUrl) {
  console.error("usage: node scripts/dock-drag-test.mjs <ws-url> <from-index> <item-delta>");
  process.exit(1);
}
const fromIndex = Number(fromArg ?? 0);
const delta = Number(deltaArg ?? 3);

const ws = new WebSocket(wsUrl);
let nextId = 1;
const pending = new Map();

function call(method, params) {
  const id = nextId++;
  ws.send(JSON.stringify({ id, method, params }));
  return new Promise((resolve, reject) => pending.set(id, { resolve, reject }));
}

async function evaluate(expression) {
  const reply = await call("Runtime.evaluate", {
    expression,
    returnByValue: true,
    awaitPromise: true,
  });
  if (reply.exceptionDetails) throw new Error(reply.exceptionDetails.text);
  return reply.result?.value;
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

ws.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  const entry = pending.get(message.id);
  if (!entry) return;
  pending.delete(message.id);
  entry.resolve(message.result ?? {});
});

ws.addEventListener("error", (error) => {
  console.error("ws error", error.message ?? "");
  process.exit(3);
});

ws.addEventListener("open", async () => {
  try {
    const orderExpr = `JSON.stringify([...document.querySelectorAll('.dock-item')].map((el) => el.getAttribute('title')))`;
    const centersExpr = `JSON.stringify([...document.querySelectorAll('.dock-item')].map((el) => { const r = el.getBoundingClientRect(); return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }; }))`;

    const before = JSON.parse(await evaluate(orderExpr));
    const centers = JSON.parse(await evaluate(centersExpr));
    console.log("before:", before.join(" | "));

    const startX = centers[fromIndex].x;
    const y = centers[fromIndex].y;
    const step = centers.length > 1 ? centers[1].x - centers[0].x : 50;
    const targetX = Math.round(startX + step * delta);
    console.log("drag", fromIndex, "->", targetX, "at y", y);

    await call("Input.dispatchMouseEvent", { type: "mousePressed", x: startX, y, button: "left", clickCount: 1, buttons: 1 });
    for (let i = 1; i <= 8; i++) {
      const x = Math.round(startX + ((targetX - startX) * i) / 8);
      await call("Input.dispatchMouseEvent", { type: "mouseMoved", x, y, button: "left", buttons: 1 });
      await sleep(30);
    }
    await call("Input.dispatchMouseEvent", { type: "mouseReleased", x: targetX, y, button: "left", clickCount: 1, buttons: 0 });
    await sleep(900);

    const after = JSON.parse(await evaluate(orderExpr));
    console.log("after: ", after.join(" | "));
    console.log("changed:", before.join("|") !== after.join("|"));
    ws.close();
    process.exit(0);
  } catch (error) {
    console.error("failed:", error.message);
    process.exit(4);
  }
});
