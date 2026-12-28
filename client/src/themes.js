export const DEFAULT_THEME_NAME = 'Obsidian';
export const STORAGE_KEY = 'terminal-settings';

export const FONT_OPTIONS = [
  'JetBrains Mono, monospace',
  'Fira Code, monospace',
  'Consolas, monospace',
  'Courier New, monospace',
  'monospace',
];

export const THEMES = {
  Obsidian: {
    background: '#0C0D10', foreground: '#ECEEF2', cursor: '#7AA2F7', cursorAccent: '#0C0D10',
    black: '#171A21', red: '#F7768E', green: '#9ECE6A', yellow: '#E0AF68', blue: '#7AA2F7',
    magenta: '#BB9AF7', cyan: '#7DCFFF', white: '#ECEEF2',
    brightBlack: '#414868', brightRed: '#FF8FA3', brightGreen: '#B9F27C', brightYellow: '#F0C674',
    brightBlue: '#8FB1FA', brightMagenta: '#C9B1FA', brightCyan: '#9CE0FF', brightWhite: '#FFFFFF',
  },
  Graphite: {
    background: '#101114', foreground: '#E4E5E8', cursor: '#C9CBD1', cursorAccent: '#101114',
    black: '#17181C', red: '#D98C8C', green: '#A8C69F', yellow: '#D4C08E', blue: '#96A8C4',
    magenta: '#B8A6C8', cyan: '#96BEC6', white: '#E4E5E8',
    brightBlack: '#4A4D55', brightRed: '#E8A6A6', brightGreen: '#BED7B6', brightYellow: '#E2D2AC',
    brightBlue: '#AEBBD1', brightMagenta: '#CBBAD8', brightCyan: '#AED0D6', brightWhite: '#FFFFFF',
  },
  'Expedition 33': {
    background: '#0A0B14', foreground: '#E8E0D0', cursor: '#C9A96E', cursorAccent: '#0A0B14',
    black: '#1A1820', red: '#C97B8A', green: '#8BAF7A', yellow: '#C9A96E', blue: '#7A9BBF',
    magenta: '#B07AAF', cyan: '#7ABFB0', white: '#E8E0D0',
    brightBlack: '#4A4858', brightRed: '#D4899A', brightGreen: '#9BBF8A', brightYellow: '#D4B97E',
    brightBlue: '#8AABCF', brightMagenta: '#C08ABF', brightCyan: '#8ACFBF', brightWhite: '#F2EAE0',
  },
  Dracula: {
    background: '#282a36', foreground: '#f8f8f2', cursor: '#ff79c6', cursorAccent: '#282a36',
    black: '#21222c', red: '#ff5555', green: '#50fa7b', yellow: '#f1fa8c', blue: '#bd93f9',
    magenta: '#ff79c6', cyan: '#8be9fd', white: '#f8f8f2',
    brightBlack: '#6272a4', brightRed: '#ff6e6e', brightGreen: '#69ff94', brightYellow: '#ffffa5',
    brightBlue: '#d6acff', brightMagenta: '#ff92df', brightCyan: '#a4ffff', brightWhite: '#ffffff',
  },
  Nord: {
    background: '#2e3440', foreground: '#d8dee9', cursor: '#88c0d0', cursorAccent: '#2e3440',
    black: '#3b4252', red: '#bf616a', green: '#a3be8c', yellow: '#ebcb8b', blue: '#81a1c1',
    magenta: '#b48ead', cyan: '#88c0d0', white: '#e5e9f0',
    brightBlack: '#4c566a', brightRed: '#bf616a', brightGreen: '#a3be8c', brightYellow: '#ebcb8b',
    brightBlue: '#81a1c1', brightMagenta: '#b48ead', brightCyan: '#8fbcbb', brightWhite: '#eceff4',
  },
  'Solarized Dark': {
    background: '#002b36', foreground: '#839496', cursor: '#268bd2', cursorAccent: '#002b36',
    black: '#073642', red: '#dc322f', green: '#859900', yellow: '#b58900', blue: '#268bd2',
    magenta: '#d33682', cyan: '#2aa198', white: '#eee8d5',
    brightBlack: '#002b36', brightRed: '#cb4b16', brightGreen: '#586e75', brightYellow: '#657b83',
    brightBlue: '#839496', brightMagenta: '#6c71c4', brightCyan: '#93a1a1', brightWhite: '#fdf6e3',
  },
};

export function resolveThemeName(name) {
  return name && THEMES[name] ? name : DEFAULT_THEME_NAME;
}
