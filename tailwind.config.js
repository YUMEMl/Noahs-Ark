/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{js,ts,jsx,tsx}"],
  // App.tsx がダーク系テーマのとき <html> に "dark" クラスを付ける。
  // 既定の "media" だと OS の設定に従い、ライトテーマでも dark: の色が出てしまう。
  darkMode: "class",
  theme: {
    extend: {},
  },
  plugins: [],
};
