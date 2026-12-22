// Runs before the first paint so that the chosen theme never flashes.
try {
  var theme = localStorage.getItem("theme");
  if (theme === "dark" || theme === "light") document.documentElement.dataset.theme = theme;
} catch {
  // Storage can be blocked: the system theme applies.
}
