import { resources } from "./resourceStore";
import { SessionAdapter } from "./sessionAdapter";

export const sessionResource = new SessionAdapter({ store: resources });
