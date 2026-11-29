import { createContext, useContext } from "react";

export interface Prefs {
  seriesHoverPreview: boolean;
}

export const PrefsContext = createContext<Prefs>({ seriesHoverPreview: true });
export const usePrefs = () => useContext(PrefsContext);
