import { mount } from "svelte";
import App from "./App.svelte";
import "./app.css";
import { demo, demoOn } from "./demo/mode";
import { i18n } from "./lib/i18n/index.svelte";

if (demo) {
  if (demoOn) (await demo.server()).install();
  // Entering the demonstration from the real application must change the server it talks to.
  else addEventListener("hashchange", () => location.hash.startsWith("#/demo") && location.reload());
}

// Before the first paint, so that no sentence appears in another language.
await i18n.follow(undefined);
mount(App, { target: document.getElementById("app")! });
