;;; tangle.el --- tangle one synthetic Org file for oso's golden fixtures  -*- lexical-binding: t -*-

;; Run by regen.sh as `emacs -Q --batch -l tangle.el FILE [ARG LINE]', with HOME set to a
;; scratch directory.  ARG is 4 for C-u or 16 for C-u C-u, with point at the start of LINE.
;; Prints "ERROR ..." if Org signals an error, so the case is not used.

(require 'org)
(require 'ob-tangle)
(setq enable-local-variables nil)
(let* ((file (expand-file-name (car command-line-args-left)))
       (arg (cadr command-line-args-left))
       (line (caddr command-line-args-left)))
  (setq command-line-args-left nil)
  (with-current-buffer (find-file-noselect file)
    (when line
      (goto-char (point-min))
      (forward-line (1- (string-to-number line))))
    (condition-case err
        (org-babel-tangle (cond ((equal arg "4") '(4))
                                ((equal arg "16") '(16))))
      (error (princ (format "ERROR %S\n" err))))))
