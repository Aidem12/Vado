import { Icon, type IconName } from "./icons";

export const Go = ({ icon, text, main, act, off }: { icon?: IconName; text: string; main?: boolean; act: () => void; off?: boolean }) =>
  <button className={`go ${main ? "" : "no"}`} disabled={off} onClick={act}>{icon && <Icon name={icon} />}{text}</button>;
