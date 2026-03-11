export const classNames = (
  ...classes: (string | undefined | null | boolean | Record<string, boolean>)[]
): string => {
  return classes
    .flatMap((cls) => {
      if (typeof cls === "string") {
        return cls;
      }

      if (typeof cls === "object" && cls !== null) {
        return Object.keys(cls).filter((key) => cls[key]);
      }

      return [];
    })
    .join(" ")
    .trim();
};
