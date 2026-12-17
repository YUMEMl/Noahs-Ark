import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
  },
  build: {
    rollupOptions: {
      // The approval window (native_confirm.rs) loads its own small page.
      input: {
        main: "index.html",
        approval: "approval.html",
      },
      output: {
        manualChunks: {
          "vendor-react": ["react", "react-dom", "zustand"],
          "vendor-markdown": ["react-markdown", "remark-gfm", "rehype-sanitize"],
          "vendor-icons": ["lucide-react"],
        },
      },
    },
  },
});
