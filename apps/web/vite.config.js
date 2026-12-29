// Relative paths, so the page works from any folder.
export default { base: "./", build: { target: "es2022", rollupOptions: { input: ["index.html", "compare.html", "design.html", "method.html"] } } };
