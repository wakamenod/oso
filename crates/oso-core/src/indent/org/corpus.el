;;; corpus.el --- what Org's indentation does on generated documents -*- lexical-binding: t -*-

;; Prints, for documents written here and generated from a fixed seed, what Org 9.8 does with
;; `org-adapt-indentation' nil (as `org-indent-mode' sets it): the column each line takes from
;; `org-indent-line', which TAB runs where it neither cycles nor moves anything, with the
;; cursor at its start; the column of the line RET opens at its end; and the
;; columns after C-M-\ over the whole text. Each line also names the element Org reads there,
;; to help read the differences. Run as
;;
;;   HOME=$(mktemp -d) emacs -Q --batch -l corpus.el > corpus.txt
;;
;; With CORPUS_INDENT_MODE=1 each document has `org-indent-mode' on, to check that its columns
;; are the same; CORPUS_COUNT sets how many documents are generated (300).
;;
;; Output, one record a line; texts escape `\' as `\\', newlines as `\n' and tabs as `\t':
;;
;;   doc TEXT          a document
;;   indent ROW COLUMN `org-indent-line' at the start of row ROW (0-based) leaves its
;;                     indentation at COLUMN
;;   ret ROW COLUMN    RET at the end of row ROW opens a line indented to COLUMN
;;   region COLUMNS    C-M-\ over all of it: each row's indentation after, space-separated
;;   elem ROW AT TYPE BEGIN POST CBEGIN CEND END PARENTS
;;                     the element Org reads at row ROW's start (AT `bol') or end (`eol'): its
;;                     type, its start, where its affiliated keywords end, its contents' start
;;                     and end (`-' for none) and its end, as 0-based offsets, and its parents
;;                     inward to out as TYPE:BEGIN:END joined by `/', the document left out

(require 'org)
(require 'cl-lib)

(defvar corpus-indent (getenv "CORPUS_INDENT_MODE")
  "Whether to turn `org-indent-mode' on in each document, as CORPUS_INDENT_MODE asks.")

(defun corpus-escape (text)
  (replace-regexp-in-string
   "\t" "\\\\t"
   (replace-regexp-in-string "\n" "\\\\n" (replace-regexp-in-string "\\\\" "\\\\\\\\" text))))

(defun corpus-load (text)
  (switch-to-buffer (get-buffer-create "corpus.org"))
  (let ((inhibit-message t))
    (erase-buffer)
    (insert text)
    (org-mode)
    (when corpus-indent (org-indent-mode 1))
    (setq-local org-adapt-indentation nil)
    (org-fold-show-all))
  (setq last-command nil))

(defun corpus-key (keys)
  (condition-case nil
      (let ((inhibit-message t)) (execute-kbd-macro (kbd keys)))
    (error nil)))

(defun corpus-offset (position)
  (if position (number-to-string (1- position)) "-"))

(defun corpus-print-element (row at)
  (let* ((element (org-element-at-point))
         (parents '())
         (parent (org-element-parent element)))
    (while (and parent (not (eq (org-element-type parent) 'org-data)))
      (push (format "%s:%s:%s" (org-element-type parent)
                    (corpus-offset (org-element-begin parent))
                    (corpus-offset (org-element-end parent)))
            parents)
      (setq parent (org-element-parent parent)))
    (princ (format "elem %d %s %s %s %s %s %s %s %s\n" row at (org-element-type element)
                   (corpus-offset (org-element-begin element))
                   (corpus-offset (org-element-post-affiliated element))
                   (corpus-offset (org-element-contents-begin element))
                   (corpus-offset (org-element-contents-end element))
                   (corpus-offset (org-element-end element))
                   (if parents (string-join (nreverse parents) "/") "-")))))

(defun corpus-rows (text)
  (length (split-string text "\n")))

(defun corpus-print (text)
  (princ (format "doc %s\n" (corpus-escape text)))
  (let ((rows (1- (corpus-rows text))))
    (corpus-load text)
    (dotimes (row rows)
      (goto-char (point-min))
      (forward-line row)
      (corpus-print-element row "bol")
      (end-of-line)
      (corpus-print-element row "eol"))
    (dotimes (row rows)
      (corpus-load text)
      (goto-char (point-min))
      (forward-line row)
      (condition-case nil
          (let ((inhibit-message t)) (org-indent-line))
        (error nil))
      (princ (format "indent %d %d\n" row (current-indentation))))
    (dotimes (row rows)
      (corpus-load text)
      (goto-char (point-min))
      (forward-line row)
      (end-of-line)
      (corpus-key "RET")
      (princ (format "ret %d %d\n" row (current-indentation))))
    (corpus-load text)
    (push-mark (point-min) t t)
    (goto-char (point-max))
    (corpus-key "C-M-\\")
    (goto-char (point-min))
    (let (columns)
      (dotimes (_ rows)
        (push (number-to-string (current-indentation)) columns)
        (forward-line 1))
      (princ (format "region %s\n" (string-join (nreverse columns) " "))))))

;;; Generated documents.

(defun corpus-pick (list) (nth (random (length list)) list))

(defun corpus-pad ()
  (corpus-pick '("" "" "" " " "  " "   " "    " "      " "\t" "  ")))

(defun corpus-word ()
  (corpus-pick '("alpha" "beta" "gamma" "delta" "text" "more words" "x" "line" "end.")))

(defun corpus-paragraph (pad)
  (mapconcat (lambda (_) (concat (if (zerop (random 3)) (corpus-pad) pad) (corpus-word)))
             (number-sequence 1 (1+ (random 3))) "\n"))

(defun corpus-blank ()
  (corpus-pick '("" "" "" "\n" "\n" "\n\n" "  \n")))

(defun corpus-item-body (column depth)
  (let ((pad (make-string column ?\s)))
    (pcase (random 6)
      (0 (concat pad (corpus-word)))
      (1 (concat (make-string (max 0 (- column (random 3))) ?\s) (corpus-word)))
      (2 (concat "\n" pad (corpus-word)))
      (3 (if (< depth 2) (corpus-list column (1+ depth)) (concat pad (corpus-word))))
      (4 (concat pad "#+begin_quote\n" pad (corpus-word) "\n" pad "#+end_quote"))
      (_ (concat pad "#+begin_example\n" (corpus-pad) (corpus-word) "\n" pad "#+end_example")))))

(defun corpus-list (column depth)
  (let ((ordered (zerop (random 3)))
        (pad (make-string column ?\s))
        (items '()))
    (dotimes (i (1+ (random 3)))
      (let* ((bullet (if ordered (format "%d%s" (1+ i) (corpus-pick '("." ")")))
                       (corpus-pick (if (> column 0) '("-" "+" "*") '("-" "+")))))
             (body (+ column (length bullet) 1))
             (head (concat pad bullet (if (zerop (random 8)) "" (concat " " (corpus-word))))))
        (push (concat head
                      (if (zerop (random 2)) ""
                        (concat "\n" (corpus-item-body body depth)))
                      (if (zerop (random 5)) "\n" ""))
              items)))
    (mapconcat #'identity (nreverse items) "\n")))

(defun corpus-element ()
  (let ((pad (corpus-pad)))
    (pcase (random 14)
      ((or 0 1 2) (corpus-paragraph pad))
      ((or 3 4 5) (corpus-list (corpus-pick '(0 0 0 1 2 3)) 0))
      (6 (concat pad ":LOGBOOK:\n" (corpus-pad) "CLOCK: [2024-01-01 Mon 10:00]\n"
                 (corpus-paragraph (corpus-pad)) "\n" (corpus-pad) ":END:"))
      (7 (let ((name (corpus-pick '("quote" "center" "example" "verse"))))
           (concat pad "#+begin_" name "\n" (corpus-paragraph (corpus-pad)) "\n"
                   (corpus-pad) "#+end_" name)))
      (8 (concat pad "#+begin_src emacs-lisp\n" pad "(x)\n" pad "#+end_src"))
      (9 (concat pad "| a | b |\n" (corpus-pad) "|---+---|\n" (corpus-pad) "| c | d |"))
      (10 (concat pad (corpus-pick '("#+NAME: n\n" "#+CAPTION: c\n" "#+TITLE: t" "#+ATTR_HTML: :x y\n"))
                  (if (zerop (random 2)) (corpus-paragraph (corpus-pad)) (corpus-list 0 0))))
      (11 (concat pad (corpus-pick '("# comment" ": fixed" "-----" ": a\n: b" "# a\n# b"))))
      (12 (concat "[fn:" (number-to-string (random 9)) "] " (corpus-word)
                  (if (zerop (random 2)) "" (concat "\n" (corpus-paragraph (corpus-pad))))))
      (_ (concat pad ":NOTES:\n" (corpus-list 0 0) "\n" (corpus-pad) ":END:")))))

(defun corpus-section ()
  (let ((parts '()))
    (dotimes (_ (random 4))
      (push (concat (corpus-element) "\n" (corpus-blank)) parts))
    (apply #'concat (nreverse parts))))

(defun corpus-heading (level)
  (concat (make-string level ?*) " " (corpus-pick '("H" "TODO Task" "Note :tag:" "")) "\n"
          (pcase (random 6)
            (0 "SCHEDULED: <2024-01-01 Mon>\n")
            (1 ":PROPERTIES:\n:ID: x\n:END:\n")
            (2 "SCHEDULED: <2024-01-01 Mon>\n:PROPERTIES:\n:A: 1\n:END:\n")
            (_ ""))))

(defun corpus-document ()
  (let ((parts (list (if (zerop (random 3)) (corpus-section) ""))))
    (dotimes (_ (1+ (random 3)))
      (push (concat (corpus-heading (1+ (random 3))) (corpus-section)) parts))
    (apply #'concat (nreverse parts))))

(defconst corpus-written
  '("* H\nbody\n  indented\n- a\n  b\nafter\n\n\ntext\n"
    "* H\n- a\n  - b\n    deep\n  more\n\n  after blank\n- c\ntext\n"
    "* H\n:LOG:\n  x\n:END:\n#+begin_quote\nq\n  q2\n#+end_quote\n| a | b |\n  y\n"
    "intro\n  x\n* H\n  x\n** H2\n x\n#+TITLE: t\n   k\n"
    "* H\n- a\n\n\n  after two blanks\n"
    "* H\n- a\n  #+begin_example\n  e\n  #+end_example\n  b\n"
    "* H\n  #+NAME: n\n  para\n  more\n"
    "[fn:1] note\nmore\n\n* H\n"))

(random "oso-org-indent-line")
(dolist (text corpus-written) (corpus-print text))
(dotimes (_ (if (getenv "CORPUS_COUNT") (string-to-number (getenv "CORPUS_COUNT")) 300))
  (corpus-print (corpus-document)))
