/** An attribute that names where something is fetched from, or where a press leads. */
const ADDRESS = /^(href|src)$/;

/** A place in the picture itself. */
const isWithin = (value: string): boolean => /^\s*#/.test(value);

/** A picture that is written out in full. */
const isWritten = (value: string): boolean => /^\s*data:image\//i.test(value);

/** A style that fetches something. One that points into the picture, as the head of an arrow does, stays. */
const FETCHES = /@import|url\(\s*["']?(?!#)/i;

/**
 * Takes out of a picture every address that is not in the picture itself. A diagram can name pictures
 * and links of other sites. Shown as an image none of them does anything, but the same picture, copied
 * and opened as a file, would fetch them and lead there.
 */
export function inert(svg: string): string {
  const picture = new DOMParser().parseFromString(svg, "image/svg+xml");
  if (picture.querySelector("parsererror")) throw new Error("The picture cannot be read");
  for (const element of picture.querySelectorAll("*")) {
    const isPicture = element.localName === "image";
    for (const attribute of [...element.attributes]) {
      const { localName, value } = attribute;
      const isKept = isWithin(value) || (isPicture && isWritten(value));
      const leads = (ADDRESS.test(localName) && !isKept) || localName === "target";
      if (leads || FETCHES.test(value)) element.removeAttributeNode(attribute);
    }
    if (element.localName === "style" && FETCHES.test(element.textContent)) element.remove();
  }
  return new XMLSerializer().serializeToString(picture);
}
