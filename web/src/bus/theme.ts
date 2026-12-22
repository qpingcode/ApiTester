// Light/dark theme for the standalone app. Dark uses the UI's built-in defaults; light sets the
// `--mt-*` tokens the MyTools host injected for its light theme (WebThemeTokens.cs), plus
// `data-theme="light"`, which the UI's stylesheet already styles.

export type Theme = 'dark' | 'light';

const StorageKey = 'api-tester.theme';

const LightTokens: Record<string, string> = {
    '--mt-surface-bg': '#F5F5F5',
    '--mt-surface': '#FFFFFF',
    '--mt-surface-alt': '#ECECEC',
    '--mt-surface-hover': '#E5E7EB',
    '--mt-text': '#1E1E1E',
    '--mt-text-muted': '#555555',
    '--mt-border': '#DDDDDD',
    '--mt-accent': '#3F6FD8',
    '--mt-accent-foreground': '#FFFFFF',
    '--mt-error': '#C62828',
    '--mt-success': '#1B7F5A',
    '--mt-shadow': '#0002',
    '--mt-overlay': '#0004',
};

export function savedTheme(): Theme {
    const stored = localStorage.getItem(StorageKey);
    if (stored === 'light' || stored === 'dark') return stored;
    return matchMedia('(prefers-color-scheme: light)').matches ? 'light' : 'dark';
}

export function applyTheme(theme: Theme, persist = false): void {
    const root = document.documentElement;
    root.dataset.theme = theme;
    root.style.colorScheme = theme;
    for (const [name, value] of Object.entries(LightTokens)) {
        if (theme === 'light') root.style.setProperty(name, value);
        else root.style.removeProperty(name);
    }
    if (persist) localStorage.setItem(StorageKey, theme);
}
