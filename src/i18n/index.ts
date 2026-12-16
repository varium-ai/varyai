import i18n, { type BackendModule } from "i18next";
import { initReactI18next } from "react-i18next";

type Language = "zh" | "zh-TW" | "en" | "ja";

const DEFAULT_LANGUAGE: Language = "zh";

async function importLocale(lang: string): Promise<Record<string, unknown>> {
  switch (lang) {
    case "en":
      return (await import("./locales/en.json")).default;
    case "ja":
      return (await import("./locales/ja.json")).default;
    case "zh-TW":
      return (await import("./locales/zh-TW.json")).default;
    case "zh":
    default:
      return (await import("./locales/zh.json")).default;
  }
}

const dynamicLocaleBackend: BackendModule = {
  type: "backend",
  init() {},
  read(language, _namespace, callback) {
    importLocale(language).then(
      (resources) => callback(null, resources),
      (error) => callback(error as Error, null),
    );
  },
};

const getInitialLanguage = (): Language => {
  if (typeof window !== "undefined") {
    try {
      const stored = window.localStorage.getItem("language");
      if (
        stored === "zh" ||
        stored === "zh-TW" ||
        stored === "en" ||
        stored === "ja"
      ) {
        return stored;
      }
    } catch (error) {
      console.warn("[i18n] Failed to read stored language preference", error);
    }
  }

  const navigatorLang =
    typeof navigator !== "undefined"
      ? (navigator.language?.toLowerCase() ??
        navigator.languages?.[0]?.toLowerCase())
      : undefined;

  if (navigatorLang === "zh") {
    return "zh";
  }

  if (
    navigatorLang?.startsWith("zh-tw") ||
    navigatorLang?.startsWith("zh-hk") ||
    navigatorLang?.startsWith("zh-mo") ||
    navigatorLang?.startsWith("zh-hant")
  ) {
    return "zh-TW";
  }

  if (navigatorLang?.startsWith("zh")) {
    return "zh";
  }

  if (navigatorLang?.startsWith("ja")) {
    return "ja";
  }

  if (navigatorLang?.startsWith("en")) {
    return "en";
  }

  return DEFAULT_LANGUAGE;
};

export const i18nReady = i18n
  .use(dynamicLocaleBackend)
  .use(initReactI18next)
  .init({
    lng: getInitialLanguage(),
    supportedLngs: ["zh", "zh-TW", "en", "ja"],
    fallbackLng: "en",
    load: "currentOnly",
    ns: ["translation"],
    defaultNS: "translation",
    partialBundledLanguages: true,

    interpolation: {
      escapeValue: false,
    },

    debug: false,
  });

export default i18n;
