import { createContext, useContext } from "react";

export interface Prefs {
  seriesHoverPreview: boolean;
  ratingPrompt: boolean;
}

export const PrefsContext = createContext<Prefs>({ seriesHoverPreview: true, ratingPrompt: true });
export const usePrefs = () => useContext(PrefsContext);
