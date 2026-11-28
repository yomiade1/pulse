// Theme: Light and Dark set data-theme; System follows the Windows setting through prefers-color-scheme.
export function applyTheme(theme: string) {
  const root = document.documentElement;
  if (theme === 'Light') root.setAttribute('data-theme', 'light');
  else if (theme === 'Dark') root.setAttribute('data-theme', 'dark');
  else root.removeAttribute('data-theme');
}
