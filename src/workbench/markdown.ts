import { marked } from "marked";
import DOMPurify from "dompurify";

export function renderMarkdown(text: string): string {
  if (!text) return "";
  const html = marked.parse(text, { async: false, breaks: true }) as string;
  return DOMPurify.sanitize(html);
}
