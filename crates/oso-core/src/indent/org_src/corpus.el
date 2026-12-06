;;; corpus.el --- what Org's TAB and RET do to a src block's code, natively, on generated documents -*- lexical-binding: t -*-

;; Prints, for documents written here and generated from a fixed seed, what `org-indent-line'
;; makes of a src block when it indents the code by the block's language (ADR 0242), with
;; `org-src-tab-acts-natively' on and `org-src-preserve-indentation' off, as Org has them by
;; default. The language is a toy one defined here, so that the records say what Org does
;; around the language's indentation, not what a language does: `probe' indents a line two
;; columns for each `(' still open before it, one level less if it starts with `)', in spaces;
;; `probe-tabs' does the same in tabs, eight columns wide. Run as
;;
;;   HOME=$(mktemp -d) emacs -Q --batch -l corpus.el > corpus.txt
;;
;; CORPUS_COUNT sets how many documents are generated for `TAB' and `RET' (400), and as many
;; again for `C-M-\', after them from a seed of their own. Each is run with
;; `org-src-content-indentation' 0 and 2.
;;
;; Output, one record a line; texts escape `\' as `\\', newlines as `\n' and tabs as `\t':
;;
;;   doc TEXT          a document
;;   run CI OP...      with `org-src-content-indentation' CI, OPs one after another, each
;;                     `tab:LINE', TAB with point at the end of line LINE's indentation, or
;;                     `ret:LINE:AT', RET with point after character AT of line LINE, or at
;;                     its end if it is shorter, or `region:FROM:TO', `C-M-\' from line FROM's
;;                     start to line TO's (the text's end past its last line), lines 0-based
;;   gives TEXT        the document after
;;   point LINE COL    where point is after, the line 0-based

(require 'org)
(require 'cl-lib)

(defun probe-depth-before ()
  "How many `(' are still open before the current line."
  (let ((end (line-beginning-position)) (depth 0))
    (save-excursion
      (goto-char (point-min))
      (while (< (point) end)
        (pcase (char-after)
          (?\( (setq depth (1+ depth)))
          (?\) (setq depth (1- depth))))
        (forward-char)))
    depth))

(defun probe-indent-line ()
  "Indents the current line two columns for each open `(', one less before a `)'."
  (let ((closer (save-excursion (back-to-indentation) (eq (char-after) ?\)))))
    (indent-line-to (* 2 (max 0 (- (probe-depth-before) (if closer 1 0)))))))

(define-derived-mode probe-mode prog-mode "Probe"
  (setq-local indent-line-function #'probe-indent-line)
  (setq-local indent-tabs-mode nil))

(define-derived-mode probe-tabs-mode prog-mode "Probe-Tabs"
  (setq-local indent-line-function #'probe-indent-line)
  (setq-local indent-tabs-mode t)
  (setq-local tab-width 8))

(setq-default indent-tabs-mode nil)
(setq org-src-preserve-indentation nil
      org-src-tab-acts-natively t
      org-startup-folded 'showall
      org-src-lang-modes (append '(("probe" . probe) ("probe-tabs" . probe-tabs))
                                 org-src-lang-modes))

(defun corpus-escape (text)
  (replace-regexp-in-string
   "\t" "\\\\t"
   (replace-regexp-in-string "\n" "\\\\n" (replace-regexp-in-string "\\\\" "\\\\\\\\" text))))

(defun corpus-run (text ci ops)
  "TEXT after OPS with content indentation CI, and point's line and column."
  (let ((org-src-content-indentation ci) (inhibit-message t))
    (with-current-buffer (get-buffer-create "corpus.org")
      (erase-buffer)
      (switch-to-buffer (current-buffer))
      (insert text)
      (org-mode)
      (dolist (op ops)
        (goto-char (point-min))
        (forward-line (nth 1 op))
        (pcase (car op)
          ('tab (back-to-indentation) (execute-kbd-macro (kbd "TAB")))
          ('ret (forward-char (min (nth 2 op) (- (line-end-position) (point))))
                (execute-kbd-macro (kbd "RET")))
          ('region (let ((from (point)))
                     (goto-char (point-min))
                     (forward-line (nth 2 op))
                     (indent-region from (point))))))
      (list (buffer-string) (1- (line-number-at-pos)) (current-column)))))

;;; Generated documents

(defun corpus-pick (list) (nth (random (length list)) list))

(defun corpus-code-line ()
  (concat (corpus-pick '("" "" "" " " "  " "    " "      " "\t" "\t  " "        "))
          (corpus-pick '("(defun f ()" "(a" "b)" ")" "))" "(x (y" "z" "(a b)" "" "" "c ;; d"
                         "(" "x)"))))

(defun corpus-block ()
  "A block, and the lines of its code, from its first."
  (let* ((indent (corpus-pick '("" "" "" " " "  " "    ")))
         (lang (corpus-pick '("probe" "probe" "probe" "probe-tabs" "probe -i" "PROBE")))
         (name (if (zerop (random 5)) (concat (corpus-pick '("" "  " " ")) "#+name: b\n") ""))
         (code (cl-loop repeat (1+ (random 6)) collect (corpus-code-line))))
    (concat name indent "#+begin_src " lang "\n"
            (mapconcat (lambda (line) (concat line "\n")) code "")
            indent "#+end_src\n")))

(defun corpus-document ()
  (concat (corpus-pick '("" "* H\n" "- item\n" "text\n" "* H\n- item\n"))
          (apply #'concat (cl-loop repeat (1+ (random 2))
                                   collect (concat (corpus-block)
                                                   (corpus-pick '("" "\n" "after\n")))))))

(defun corpus-code-lines (text)
  "The 0-based lines of TEXT that are a src block's code, each with its length."
  (with-temp-buffer
    (insert text)
    (let ((lines '()) (in nil) (line 0))
      (goto-char (point-min))
      (while (not (eobp))
        (let ((this (buffer-substring (point) (line-end-position))))
          (cond ((string-match-p "\\`[ \t]*#\\+begin_src" this) (setq in t))
                ((string-match-p "\\`[ \t]*#\\+end_src" this) (setq in nil))
                (in (push (cons line (length this)) lines))))
        (setq line (1+ line))
        (forward-line 1))
      (nreverse lines))))

(defun corpus-ops (text)
  "One or two operations on TEXT's code lines, each line counted after the RETs before it."
  (let ((code (corpus-code-lines text)) (breaks '()))
    (cl-loop repeat (1+ (random 2))
             collect (let* ((line (corpus-pick code))
                            (row (+ (car line) (cl-count-if (lambda (at) (< at (car line))) breaks))))
                       (if (zerop (random 3))
                           (progn (push (car line) breaks)
                                  (list 'ret row (random (1+ (cdr line)))))
                         (list 'tab row))))))

(defvar corpus-written
  '(("#+begin_src probe\n(defun f ()\n(a b))\n#+end_src\n" (tab 2))
    ("#+begin_src probe\n    (defun f ()\n    (a b))\n    (g)\n#+end_src\n" (tab 2))
    ("- item\n  #+begin_src probe\n  (defun f ()\n  (a b))\n  #+end_src\n" (tab 3))
    ("#+begin_src probe\n(defun f ()\n#+end_src\n" (ret 1 11))
    ("#+begin_src probe -i\n    (defun f ()\n(a b))\n#+end_src\n" (tab 2))
    ("#+begin_src probe\n  (defun f ()\n \n  (a b))\n#+end_src\n" (tab 3))
    ("#+begin_src probe-tabs\n(a\n(b\nc))\n#+end_src\n" (tab 3) (tab 2))
    ("#+name: x\n  #+begin_src probe\n(a\nb)\n  #+end_src\n" (tab 3))
    ("#+begin_src probe\n(a (b))\n#+end_src\n" (ret 1 3))))

(defun corpus-region (text)
  "A `C-M-\\' over TEXT, from a line to a later one, maybe after a `TAB'."
  (let* ((lines (1+ (cl-count ?\n text)))
         (from (random lines))
         (to (+ from 1 (random (- (1+ lines) from))))
         (code (corpus-code-lines text)))
    (append (when (and code (zerop (random 4))) (list (list 'tab (car (corpus-pick code)))))
            (list (list 'region from to)))))

(defvar corpus-region-written
  '(("#+begin_src probe\n(a\nb\n(c\nd))\n#+end_src\n" (region 0 5))
    ("* H\n  #+begin_src probe\n(a\n  b)\n    #+end_src\nafter\n" (region 0 6))
    ("- item\n#+begin_src probe\n(a\nb)\n#+end_src\n" (region 3 4))
    ("#+begin_src probe\n(a\nb)\n#+end_src\n" (region 0 1))
    ("#+begin_src probe\n(a\nb)\n#+end_src\n" (region 3 4))
    ("#+begin_src probe -i\n  (a\nb)\n#+end_src\n" (region 0 4))
    ("#+begin_src probe\n(a\n\n  \nb)\n#+end_src\n" (region 0 6))
    ("#+begin_src probe-tabs\n(a\n(b\n(c\n(d\n(e\nf)))))\n#+end_src\n" (region 0 8))
    ("#+begin_src PROBE\n  a\n    b\nc\n#+end_src\n" (region 0 5))))

(let ((count (string-to-number (or (getenv "CORPUS_COUNT") "400"))))
  (random "oso-org-src-indent")
  (dolist (case (append corpus-written
                        (cl-loop repeat count
                                 collect (let ((text (corpus-document)))
                                           (cons text (corpus-ops text))))
                        (progn (random "oso-org-src-region") corpus-region-written)
                        (cl-loop repeat count
                                 collect (let ((text (corpus-document)))
                                           (cons text (corpus-region text))))))
    (let ((text (car case)) (ops (cdr case)))
      (princ (format "doc %s\n" (corpus-escape text)))
      (dolist (ci '(0 2))
        (let ((result (corpus-run text ci ops)))
          (princ (format "run %d %s\n" ci
                         (mapconcat (lambda (op)
                                      (mapconcat (lambda (part) (format "%s" part)) op ":"))
                                    ops " ")))
          (princ (format "gives %s\n" (corpus-escape (nth 0 result))))
          (princ (format "point %d %d\n" (nth 1 result) (nth 2 result))))))))
