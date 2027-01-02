// The other Tauri modules the app imports, as no-ops for the web demo and the self-hosted
// web version.
import pkg from "../../package.json";

export const listen = async () => () => {};
export const getVersion = async () => pkg.version;
export const openUrl = async (url: string) => {
  window.open(url, "_blank", "noopener");
};
export const relaunch = async () => {};
export type Update = {
  version: string;
  body?: string;
  downloadAndInstall: (
    cb: (e: { event: string; data: { contentLength?: number; chunkLength: number } }) => void,
  ) => Promise<void>;
};
export const check = async (): Promise<Update | null> => null;
export const isPermissionGranted = async () => false;
export const requestPermission = async () => "denied";
export const sendNotification = () => {};
export const cancelAll = async () => {};
export const Schedule = { at: (date: Date) => ({ at: { date } }) };
export const scan = async () => {
  throw new Error("no camera in the web demo");
};
export const cancel = async () => {};
