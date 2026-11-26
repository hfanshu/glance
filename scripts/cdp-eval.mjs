// One-shot CDP eval: prints the JSON result of an expression evaluated in a page.
// Usage: node scripts/cdp-eval.mjs <ws-url> "<expression>"
import { readFileSync } from "node:fs";

let [wsUrl, expression] = process.argv.slice(2);
// `--file` keeps shell quoting out of the picture for anything non-trivial.
if (expression === "--file") {
  expression = readFileSync(process.argv[4], "utf8");
}
if (!wsUrl || !expression) {
  console.error('usage: node cdp-eval.mjs <websocket-url> "<expression>" | --file <path>');
  process.exit(1);
}

const ws = new WebSocket(wsUrl);
const timer = setTimeout(() => {
  console.error("timeout");
  process.exit(2);
}, 15000);

ws.addEventListener("open", () => {
  ws.send(
    JSON.stringify({
      id: 1,
      method: "Runtime.evaluate",
      params: { expression, returnByValue: true, awaitPromise: true },
    }),
  );
});

ws.addEventListener("message", (event) => {
  const message = JSON.parse(event.data);
  if (message.id !== 1) return;
  clearTimeout(timer);
  if (message.result?.exceptionDetails) {
    console.log("EXCEPTION:", message.result.exceptionDetails.text,
      message.result.exceptionDetails.exception?.description ?? "");
  } else {
    const value = message.result?.result?.value;
    console.log(typeof value === "string" ? value : JSON.stringify(value));
  }
  ws.close();
  process.exit(0);
});

ws.addEventListener("error", () => {
  console.error("ws error");
  process.exit(3);
});
