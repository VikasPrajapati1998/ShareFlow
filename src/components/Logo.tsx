/** The ShareFlow mark: two opposite arrows that form an S. Same drawing as assets/logo.svg. */
export function Logo({ size }: { size: number }) {
  return (
    <svg
      viewBox="0 0 1024 1024"
      width={size}
      height={size}
      className="shrink-0 rounded-[22%] ring-1 ring-line"
      aria-hidden="true"
    >
      <rect width="1024" height="1024" rx="228" fill="#13201F" />
      <g fill="none" strokeWidth="84" strokeLinecap="round" strokeLinejoin="round">
        <path
          stroke="#3FC7B5"
          d="M512 512H606A100 100 0 0 1 606 712H292M384 620L292 712L384 804"
        />
        <path
          stroke="#FF7A3D"
          d="M732 312H418A100 100 0 0 0 418 512H512M640 220L732 312L640 404"
        />
      </g>
    </svg>
  );
}
