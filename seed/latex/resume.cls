\NeedsTeXFormat{LaTeX2e}
\ProvidesClass{resume}[2026/03/02 Minimal resume class]

\LoadClass[11pt]{article}
\RequirePackage[empty]{fullpage}
\RequirePackage{titlesec}
\RequirePackage{enumitem}

\setlength{\parindent}{0pt}
\setlength{\parskip}{0pt}
\pagenumbering{gobble}

\titleformat{\section}{\large\bfseries}{}{0em}{}
\titlespacing*{\section}{0pt}{4pt}{2pt}

\makeatletter
\def\@name{}
\def\@addressa{}
\def\@addressb{}
\newif\if@addressaset
\@addressasetfalse

\newcommand{\name}[1]{\gdef\@name{#1}}
\newcommand{\address}[1]{%
  \if@addressaset
    \gdef\@addressb{#1}%
  \else
    \gdef\@addressa{#1}%
    \@addressasettrue
  \fi
}

\AtBeginDocument{%
  \begin{center}{\LARGE\bfseries \@name}\end{center}
  \ifx\@addressa\empty\else\begin{center}\@addressa\end{center}\fi
  \ifx\@addressb\empty\else\begin{center}\@addressb\end{center}\fi
}
\makeatother

\newenvironment{rSection}[1]{
  \vspace{2pt}
  {\bfseries #1}
  \vspace{2pt}\hrule\vspace{4pt}
  \begin{list}{}{
    \setlength{\leftmargin}{0em}
    \setlength{\rightmargin}{0em}
    \setlength{\itemsep}{2pt}
    \setlength{\parsep}{0pt}
  }
  \item[]
}{
  \end{list}
  \vspace{-2pt}
}
