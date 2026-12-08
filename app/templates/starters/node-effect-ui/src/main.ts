// The entry module: mount App into #app and keep it mounted. Only platform
// Layers are provided here; each component provides its own domain Layers.
import { BrowserHost } from "@effect/ui/html"
import { Effect, Layer } from "effect"
import { FetchHttpClient } from "effect/http"
import { App } from "./App.js"

const Main = BrowserHost.mount(App, {}, document.getElementById("app")!).pipe(Layer.provide(FetchHttpClient.layer))

// A mount that fails ends its fiber, and runFork reported that nowhere: the
// page stayed blank with no error in the browser console (2026-12-08, a
// model's Himalaya map, which now shows "Service not found: app/Peaks").
// runPromise rejects with the failure, so it reaches the console and the page.
Effect.runPromise(Layer.launch(Main)).catch((e: unknown) => {
  console.error("The app failed to start:", e)
  document.getElementById("app")!.textContent = `The app failed to start: ${e instanceof Error ? e.message : String(e)}`
})
