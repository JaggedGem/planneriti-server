import tailwindcss from "@tailwindcss/vite";
import { tanstackRouter } from "@tanstack/router-plugin/vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath, URL } from "node:url";
import { defineConfig, loadEnv } from "vite";

const envDir = fileURLToPath(new URL("../", import.meta.url));

export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, envDir, "");
  const proxy = {
    "^/api/admin(?:/|$)": {
      target: env.API_PROXY_TARGET || "http://127.0.0.1:3000",
      rewrite: (path: string) => path.replace(/^\/api/, ""),
    },
  };

  return {
    envDir,
    plugins: [
      tanstackRouter({ target: "react", autoCodeSplitting: true }),
      react(),
      tailwindcss(),
    ],
    resolve: {
      alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
    },
    build: {
      rolldownOptions: {
        output: {
          // The OCR worker expects ron.traineddata.gz inside the model directory.
          assetFileNames: (asset) => asset.names.includes("ron.traineddata.gz")
            ? "assets/ocr/[hash]/[name][extname]"
            : "assets/[name]-[hash][extname]",
        },
      },
    },
    server: { proxy, strictPort: true },
    preview: { proxy, strictPort: true },
  };
});
