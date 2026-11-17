import { createRoot } from "react-dom/client";
import ChatApp from "./ChatApp";
import type { ChatProps } from "./types";
import "./chat.css";

export function mountChat(el: HTMLElement, props: ChatProps): () => void {
  const root = createRoot(el);
  root.render(<ChatApp {...props} />);
  return () => root.unmount();
}
