import { marked } from "marked";
import DOMPurify from "dompurify";

export function Markdown({ text }: { text: string }) {
  const html = DOMPurify.sanitize(marked.parse(text) as string);
  return <div className="md" dangerouslySetInnerHTML={{ __html: html }} />;
}
