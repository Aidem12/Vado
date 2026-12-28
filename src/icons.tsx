// The few icons Vado uses, as 24 × 24 paths (Material shapes).
const paths = {
  computer: "M20,18c1.1,0 1.99,-.9 1.99,-2L22,6c0,-1.1 -.9,-2 -2,-2H4c-1.1,0 -2,.9 -2,2v10c0,1.1 .9,2 2,2H0v2h24v-2h-4zM4,6h16v10H4V6z",
  deck: "M21,6H3c-1.1,0 -2,.9 -2,2v8c0,1.1 .9,2 2,2h18c1.1,0 2,-.9 2,-2V8c0,-1.1 -.9,-2 -2,-2zM21,16H3V8h18v8zM6,15h2v-2h2v-2H8V9H6v2H4v2h2zM14.5,12m-1.5,0a1.5,1.5 0,1 1,3 0a1.5,1.5 0,1 1,-3 0M18.5,9m-1.5,0a1.5,1.5 0,1 1,3 0a1.5,1.5 0,1 1,-3 0",
  check: "M9,16.17L4.83,12l-1.42,1.41L9,19 21,7l-1.41,-1.41z",
  swap: "M6.99,11L3,15l3.99,4v-3H14v-2H6.99v-3zM21,9l-3.99,-4v3H10v2h7.01v3L21,9z",
  add: "M19,13h-6v6h-2v-6H5v-2h6V5h2v6h6v2z",
  refresh: "M17.65,6.35C16.2,4.9 14.21,4 12,4c-4.42,0 -7.99,3.58 -7.99,8s3.57,8 7.99,8c3.73,0 6.84,-2.55 7.73,-6h-2.08c-.82,2.33 -3.04,4 -5.65,4 -3.31,0 -6,-2.69 -6,-6s2.69,-6 6,-6c1.66,0 3.14,.69 4.22,1.78L13,11h7V4l-2.35,2.35z",
  wifi: "M1,9l2,2c4.97,-4.97 13.03,-4.97 18,0l2,-2C16.93,2.93 7.08,2.93 1,9zM9,17l3,3 3,-3c-1.65,-1.66 -4.34,-1.66 -6,0zM5,13l2,2c2.76,-2.76 7.24,-2.76 10,0l2,-2C15.14,9.14 8.87,9.14 5,13z",
  bluetooth: "M17.71,7.71L12,2h-1v7.59L6.41,5 5,6.41 10.59,12 5,17.59 6.41,19 11,14.41V22h1l5.71,-5.71 -4.3,-4.29 4.3,-4.29zM13,5.83l1.88,1.88L13,9.59V5.83zM14.88,16.29L13,18.17v-3.76l1.88,1.88z",
  back: "M20,11H7.83l5.59,-5.59L12,4l-8,8 8,8 1.41,-1.41L7.83,13H20v-2z",
};
export type IconName = keyof typeof paths;

export const Icon = ({ name, size = 20 }: { name: IconName; size?: number }) =>
  <svg viewBox="0 0 24 24" width={size} height={size} fill="currentColor" aria-hidden="true"><path d={paths[name]} /></svg>;

export const kindIcon = (kind: string): IconName => kind === "deck" ? "deck" : "computer";
