import {applyTheme, savedTheme} from './theme.js';

// Apply the saved theme before the UI mounts, so it never flashes the other theme.
applyTheme(savedTheme());

// Stand-in for `@qping/plugin-bus/web`: the same client surface the UI uses
// (call / on / i18n / HostEvents), backed by HTTP calls to the local Rust server.

export const HostEvents = {
    Initialize: 'host.event.initialize',
    Search: 'host.event.search',
    Key: 'host.event.key',
    DetailAction: 'host.event.detailAction',
    LanguageChanged: 'host.event.languageChanged',
    ThemeChanged: 'host.event.themeChanged',
    InputActionCaptured: 'host.event.inputActionCaptured',
} as const;

type TranslationOptions = Record<string, unknown> & { defaultValue: string; translatorComment?: string };

const PlaceholderPattern = /\{\{\s*([A-Za-z_][A-Za-z0-9_.-]*)\s*\}\}/g;
const SupportedLocales = ['en-US', 'zh-CN'];
const DefaultLocale = 'en-US';
const TokenParameter = 'token';
const TokenStorageKey = 'api-tester.token';
const TokenHeader = 'X-Api-Tester-Token';
const LocaleParameter = 'lang';

class StandaloneI18n {
    #locale = DefaultLocale;
    #messages: Record<string, string> = {};

    get language(): string {
        return this.#locale;
    }

    configure(payload: { locale?: string; messages?: Record<string, string> } | null | undefined): void {
        if (!payload) return;
        if (typeof payload.locale === 'string') this.#locale = payload.locale;
        this.#messages = payload.messages || {};
    }

    t(key: string, options: TranslationOptions): string {
        const template = Object.hasOwn(this.#messages, key) ? this.#messages[key] : options.defaultValue;
        return template.replace(PlaceholderPattern, (placeholder, name: string) => {
            const value = options[name];
            return value === undefined || value === null ? placeholder : String(value);
        });
    }

    apply(root: ParentNode = document): void {
        root.querySelectorAll<HTMLElement>('[data-i18n]').forEach(element => {
            const key = element.dataset.i18n || '';
            const defaultValue = element.dataset.i18nDefaultValue ?? element.textContent ?? key;
            element.textContent = this.t(key, {defaultValue});
        });
        document.documentElement.lang = this.#locale;
    }
}

export const mytoolsI18n = new StandaloneI18n();

function sessionToken(): string {
    const fromUrl = new URLSearchParams(location.search).get(TokenParameter);
    if (fromUrl) {
        sessionStorage.setItem(TokenStorageKey, fromUrl);
        return fromUrl;
    }
    return sessionStorage.getItem(TokenStorageKey) || '';
}

function preferredLocale(): string {
    const requested = new URLSearchParams(location.search).get(LocaleParameter) || navigator.language || DefaultLocale;
    return SupportedLocales.find(locale => locale.toLowerCase() === requested.toLowerCase()) ||
        SupportedLocales.find(locale => locale.split('-')[0] === requested.split('-')[0].toLowerCase()) ||
        DefaultLocale;
}

async function loadMessages(locale: string): Promise<Record<string, string>> {
    try {
        const response = await fetch(`i18n/${locale}.json`);
        return response.ok ? await response.json() : {};
    } catch {
        return {};
    }
}

export interface WebBusClient {
    call<T = unknown>(method: string, payload?: unknown): Promise<T>;
    on(route: string, handler: (payload: never) => void): () => void;
    i18n: StandaloneI18n;
    close(): void;
}

export function createWebBusClient(): WebBusClient {
    const token = sessionToken();
    const handlers = new Map<string, Set<(payload: never) => void>>();
    const lastPayloads = new Map<string, unknown>();

    const emit = (route: string, payload: unknown) => {
        lastPayloads.set(route, payload);
        for (const handler of handlers.get(route) || []) handler(payload as never);
    };

    void (async () => {
        const locale = preferredLocale();
        const messages = await loadMessages(locale);
        mytoolsI18n.configure({locale, messages});
        mytoolsI18n.apply();
        emit(HostEvents.Initialize, {locale, messages, pluginId: 'api-tester'});
    })();

    async function call<T>(method: string, payload?: unknown): Promise<T> {
        const response = await fetch(`rpc/${encodeURIComponent(method)}`, {
            method: 'POST',
            headers: {'Content-Type': 'application/json', 'Accept-Language': mytoolsI18n.language, [TokenHeader]: token},
            body: JSON.stringify(payload ?? {}),
        });
        if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
        return await response.json() as T;
    }

    return {
        call,
        on(route, handler) {
            if (!handlers.has(route)) handlers.set(route, new Set());
            handlers.get(route)!.add(handler);
            if (lastPayloads.has(route)) handler(lastPayloads.get(route) as never);
            return () => handlers.get(route)?.delete(handler);
        },
        i18n: mytoolsI18n,
        close() {
            handlers.clear();
            lastPayloads.clear();
        },
    };
}
