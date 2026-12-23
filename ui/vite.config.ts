import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
    },
  },
  server: {
    port: 5173,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 5174,
        }
      : undefined,
    watch: {
      ignored: ["**/crates/**", "**/target/**"],
    },
  },
  build: {
    target: ["es2022", "chrome115", "safari16"],
    minify: "esbuild",
    sourcemap: false,
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (!id.includes("node_modules")) return undefined;
          if (id.includes("react-markdown") || id.includes("remark-") || id.includes("mdast") || id.includes("micromark") || id.includes("unist") || id.includes("hast")) {
            return "vendor-markdown";
          }
          if (id.includes("@tanstack/")) {
            return "vendor-table";
          }
          if (id.includes("recharts") || id.includes("d3-")) {
            return "vendor-charts";
          }
          if (id.includes("shiki")) {
            return "vendor-shiki";
          }
          if (id.includes("@base-ui") || id.includes("@shadcn") || id.includes("cmdk") || id.includes("lucide-react") || id.includes("react-resizable-panels") || id.includes("sonner")) {
            return "vendor-ui";
          }
          if (id.includes("zustand") || id.includes("@tauri-apps")) {
            return "vendor-state";
          }
          return undefined;
        },
      },
    },
  },
});
