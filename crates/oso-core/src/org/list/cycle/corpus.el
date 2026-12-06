;;; corpus.el --- What TAB on an empty list item does, for oso's tests -*- lexical-binding: t -*-

;; Prints `corpus.txt': for a fixed list and a seeded random set of synthetic Org documents
;; with one empty item (a bullet, perhaps a counter or a checkbox, and nothing else), what
;; Org's `TAB' at that item's line end does after one, two, three and four presses, each run
;; as one keyboard macro so that Org's `last-command' check sees the earlier ones: the whole
;; text after, where point is and what Org said or signalled. `org-cycle-item-indentation'
;; moves the item and writes the list back as `org-list-write-struct' does, which may change
;; other lines too. Offsets are 0-based bytes (the documents are ASCII). Run it in a scratch
;; directory, with no init file and a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `doc TEXT' and `at N', the empty item's line end; then `tab K POINT SAID TEXT' for
;; K presses (line breaks in TEXT and SAID written `\n', tabs `\t', SAID `-' for nothing,
;; spaces in SAID written `_').

(require 'org)

(defvar lc-said nil)
(advice-add 'message :around
            (lambda (f fmt &rest args)
              (when fmt (setq lc-said (apply #'format-message fmt args)))
              (apply f fmt args)))

(defun lc-escape (text)
  (replace-regexp-in-string "\t" "\\\\t" (replace-regexp-in-string "\n" "\\\\n" text)))

(defun lc-pick (list) (nth (random (length list)) list))

(defun lc-bullet (ordered number indent)
  "A bullet; `*' only indented, as at the margin it starts a heading."
  (if ordered
      (format "%d%s" number (lc-pick '("." "." ")")))
    (lc-pick (if (> indent 0) '("-" "-" "+" "*") '("-" "-" "+")))))

(defun lc-list ()
  "Lines of a random list, one of its items empty, as a string."
  (let* ((count (+ 2 (random 6)))
         (empty (random count))
         (base (lc-pick '(0 0 0 2)))
         (depth 0) (lines nil)
         (numbers (make-vector 8 0))
         (ordered (vector (zerop (random 3)) (zerop (random 3)) (zerop (random 3))
                          nil nil nil nil nil))
         ;; The column each depth's items start at: Org's own, or off by a column or two.
         (columns (make-vector 8 0)))
    (aset columns 0 base)
    (dotimes (index count)
      (setq depth (if (zerop index) 0
                    (max 0 (min 3 (+ depth (lc-pick '(-1 0 0 1 1)))))))
      ;; An empty item has no children: the item after it is no deeper.
      (when (and (= index (1+ empty)) (> depth (aref columns 7)))
        (setq depth (aref columns 7)))
      (aset numbers depth (1+ (aref numbers depth)))
      (dotimes (deeper (- 7 depth)) (aset numbers (+ depth deeper 1) 0))
      (let* ((number (if (zerop (random 8)) (+ 2 (random 5)) (aref numbers depth)))
             (bullet (lc-bullet (aref ordered depth) number (aref columns depth)))
             (spaces (lc-pick '(" " " " " " "  " "\t")))
             (counter (if (and (aref ordered depth) (zerop (random 8))) "[@4] " ""))
             (box (lc-pick '("" "" "" "[ ] " "[X] " "[-] ")))
             (indent (aref columns depth))
             (line (concat (make-string indent ?\s) bullet spaces counter box)))
        (aset columns (1+ depth)
              (+ indent (length bullet) (length spaces) (lc-pick '(0 0 0 0 1 2))))
        (if (= index empty)
            (progn
              (aset columns 7 depth)
              (push (string-trim-right
                     (concat (make-string indent ?\s) bullet " " counter
                             (lc-pick '("" "" "[ ]"))))
                    lines))
          (push (concat line (format "item %d" index)) lines)
          (when (zerop (random 4))
            (push (concat (make-string (aref columns (1+ depth)) ?\s) "body") lines))
          (when (zerop (random 8)) (push "" lines)))))
    (mapconcat #'identity (nreverse lines) "\n")))

(defun lc-doc ()
  (concat (lc-pick '("* H\n" "* H\n" "")) (lc-list) "\n" (lc-pick '("" "after\n" "* G\n"))))

(defun lc-empty-line-end (text)
  "The end of the empty item's line: the one item line with nothing after its bullet."
  (let ((found nil))
    (with-temp-buffer
      (insert text)
      (let ((org-inhibit-startup t)) (org-mode))
      (goto-char (point-min))
      (while (and (not found) (not (eobp)))
        (when (and (looking-at org-list-full-item-re)
                   (string-blank-p (buffer-substring (match-end 0) (line-end-position)))
                   (not (match-string 4)))
          (setq found (line-end-position)))
        (forward-line 1)))
    found))

(defun lc-case (text at keys)
  (erase-buffer)
  (insert text)
  (let ((org-startup-folded 'showeverything)) (org-mode))
  (goto-char at)
  (setq lc-said nil last-command nil)
  (condition-case err
      (execute-kbd-macro (kbd keys))
    (error (setq lc-said (format "ERROR %s" (error-message-string err)))))
  (format "%d %s %s" (1- (point))
          (if (and lc-said (not (string-empty-p lc-said)))
              (replace-regexp-in-string " " "_" (lc-escape lc-said))
            "-")
          (lc-escape (buffer-string))))

(random "oso-org-empty-item")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(switch-to-buffer (get-buffer-create "items.org"))
(dolist (text (append '("* H\n- a\n- \n"
                        "* H\n- a\n  - b\n  - \n"
                        "* H\n- \n"
                        "* H\n- a\n  - \n  - c\n"
                        "* H\n1. a\n2. \n3. c\n"
                        "* H\n- [ ] a\n  - [X] b\n  - [ ]\n"
                        "* H\n- a\n    - b\n- \n"
                        "* H\n-   a\n+ \n")
                      (let (docs) (dotimes (_ 400) (push (lc-doc) docs)) (nreverse docs))))
  (let ((at (lc-empty-line-end text)))
    (when at
      (princ (format "doc %s\nat %d\n" (lc-escape text) (1- at)))
      (dolist (count '(1 2 3 4))
        (princ (format "tab %d %s\n" count
                       (lc-case text at (mapconcat #'identity (make-list count "TAB") " "))))))))

;;; corpus.el ends here
