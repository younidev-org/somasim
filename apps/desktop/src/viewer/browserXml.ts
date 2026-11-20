// Supply the XML DOM operations vtk.js's browser reader needs without Node.js shims.
export function create(xml: string) {
  const document = new DOMParser().parseFromString(xml, "application/xml");
  const node = document.documentElement;
  if (node.localName === "parsererror") throw new Error("Invalid VTK XML.");
  return {
    root: () => ({
      node,
      filter: (test: (candidate: { node: Element }) => boolean) =>
        Array.from(node.querySelectorAll("*"), child => ({ node: child })).filter(test),
    }),
  };
}
