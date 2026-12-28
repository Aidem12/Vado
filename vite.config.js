import preact from "@preact/preset-vite";
import { defineConfig } from "vite";

export default defineConfig({ plugins: [preact()], clearScreen: false, server: { port: 1431, strictPort: true }, build: { target: "chrome120", modulePreload: false } });
