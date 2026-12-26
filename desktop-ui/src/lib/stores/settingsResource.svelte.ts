import { resources } from "./resourceStore";
import { RiskAdapter } from "./riskAdapter";
import { SettingsAdapter } from "./settingsAdapter";

export const settingsResource = new SettingsAdapter({ store: resources });

export const riskResource = new RiskAdapter({ store: resources });
